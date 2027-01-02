//! A1, the entry (docs/design/next/page.md 21.2, 21.7): the local API through a real
//! `workriver-next serve` process on a temporary data directory with made-up records, every
//! request a plain HTTP/1.1 exchange on loopback, so that each header sent and answered is
//! the test's own. The records are written before the daemon starts, through the owners'
//! functions (tests/node/world.rs); the callers are the user (a page's session),
//! the project's manager, a worker of an intent and a
//! blind reviewer, each by its own token.

mod alone;
mod node;
#[path = "entry/account.rs"]
mod account;
#[path = "entry/product.rs"]
mod product;
#[path = "entry/first_release.rs"]
mod first_release;
#[path = "entry/harnesses.rs"]
mod harnesses;
#[path = "entry/jobs.rs"]
mod jobs;
#[path = "entry/brief.rs"]
mod brief;
#[path = "entry/rules.rs"]
mod rules;

use std::collections::BTreeSet;
use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use node::stream::Stream;
use node::world::*;
use node::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use workriver::access::Role;
use workriver::ids::{AgentId, ApprovalId, FindingId, Fresh, IntentId, LineId, MergeRequestId, MessageId, ProjectId, TaskId, TodoId};
use workriver::projects::{self, NewProject};
use workriver::views;
use workriver::work::{Delivery, FindingState, Kind, Level, NewTask};
use workriver_sidecar::process::{System, Table, runs, table::Hold};
use workriver_unit::Backend;

const EXE: &str = env!("CARGO_BIN_EXE_workriver-next");

// --- a daemon ---

/// A process listed by this fixture. A later launch can replace its on-disk record.
struct ListedProcess {
    hold: Hold,
    start: u64,
}

impl ListedProcess {
    fn new(item: &Value) -> Self {
        let pid = u32::try_from(item["pid"].as_u64().unwrap()).unwrap();
        Self { hold: System.hold(pid).unwrap(), start: item["start"].as_u64().unwrap() }
    }

    fn running(&self) -> Result<bool, String> {
        runs(&System, self.hold.pid, self.start)
    }

    fn signal(&self, sig: i32) -> Result<bool, String> {
        if !self.running()? {
            return Ok(false);
        }
        System.signal(&self.hold, sig).map_err(|e| e.to_string())
    }
}

#[path = "node/served.rs"]
mod served;

struct Serve {
    pair: served::Pair,
    stopped: Option<(ListedProcess, PathBuf)>,
}

impl std::ops::Deref for Serve {
    type Target = served::Pair;
    fn deref(&self) -> &Self::Target { &self.pair }
}

fn empty(data: &Path) {
    let out = Command::new(EXE).args(["seed", "--data"]).arg(data).args(["--profile", "empty"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

impl Serve {
    fn command(data: &Path) -> Command {
        let mut cmd = Command::new(EXE);
        cmd.args(["serve", "--data"]).arg(data).args(["--port", "0"]);
        cmd.env("RUST_LOG", "debug").env_remove("WORKRIVER_TOKEN");
        cmd.env("SHELL", node::login_shell(data.parent().unwrap(), ""));
        cmd
    }

    /// `serve` on `data` as the user, once it says it serves.
    fn start(data: &Path) -> Serve {
        Serve::with(data, &[]).unwrap_or_else(|e| panic!("serve did not start: {e}"))
    }

    /// Prepare the account after the service starts. Restarts use with_log directly.
    fn with(data: &Path, env: &[(&str, &str)]) -> Result<Serve, String> {
        let s = Self::with_log(data, env, None)?;
        account::prepare(&s);
        Ok(s)
    }

    fn with_log(data: &Path, env: &[(&str, &str)], lines: Option<std::sync::mpsc::Sender<String>>) -> Result<Serve, String> {
        let log = data.with_extension(format!("serve-{}.log", std::process::id()));
        let mut cmd = Serve::command(data);
        cmd.envs(env.iter().copied());
        let deadline = Duration::from_secs(60);
        let pair = match lines {
            None => served::Pair::spawn(cmd, data, &log, deadline, None),
            Some(lines) => served::Pair::with_log(cmd, data, &log, deadline, None, data, false, Some(lines)),
        }?;
        Ok(Serve { pair, stopped: None })
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        // Even on unwind, undo the unreadable directory and end the harness that
        // cannot read the end file. Keep its identity until we see it gone.
        if let Some((harness, dir)) = &self.stopped {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            if let Err(e) = harness.signal(libc::SIGKILL) {
                eprintln!("ending stopped harness {}: {e}", harness.hold.pid);
            }
        }
        // Pair checks the same harness file and waits for its process.
    }
}

/// `workriver-next <args>` with `env` and none of this process's markers: its exit, stdout
/// and stderr.
fn run(args: &[&str], env: &[(&str, &str)]) -> (bool, String, String) {
    let out = Command::new(EXE).args(args).env_remove("WORKRIVER_TOKEN").envs(env.iter().copied()).output().unwrap();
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

    /// Every value of `name`, in order.
    fn all(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect()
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
    let mut s = send_request(port, method, path, head, body);
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    parse(&raw)
}

fn send_request(port: u16, method: &str, path: &str, head: &[(&str, &str)], body: Option<&str>) -> TcpStream {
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
    s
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
    /// A gate of the first team, waiting: its card is in its thread.
    gate: TaskId,
    /// A worker of the second intent.
    other_worker: String,
    /// The second intent's teamlead.
    other_teamlead: String,
    worker_id: AgentId,
    /// A team that finished (W17 can be done), its teamlead closed.
    finished: Team,
    /// A second project whose manager the user closed (W6 can start it again).
    ended_project: ProjectId,
    ended_manager: AgentId,
    /// The manager, the teamlead, the worker, the blind reviewer, the other intent's worker
    /// and its teamlead, for [`served`].
    agents: Vec<AgentId>,
}

/// What the worker's last close found, as `agents` records it: the processes, R19's part.
const CLOSE_OUTCOME: &str = r#"{"ended":[{"pid":4242,"start":"1700000000","marker":"wr-marker"}],"alive":[],"unverifiable":[]}"#;

impl Fx {
    /// A project with two teams; the first has a line with a merge request, an implement task
    /// and a blind review of it, a worker and a blind reviewer; the second (ranked after) a
    /// queued request. Then the data directory names its machine, for `serve`.
    fn new() -> Fx {
        Fx::with(|_, _, _| ())
    }

    /// [`Fx::new`], with `extra` written to the records before they are copied (the world, the
    /// first team, the worker).
    fn with(extra: impl FnOnce(&World, &Team, &(workriver::access::AgentRef, Calling))) -> Fx {
        let w = World::new();
        // What the tests do with a merge request needs no yes: what asks for one turns it on.
        w.merges_need(projects::MergeYes::None);
        let team = w.team("first");
        let other = w.team("second");
        let line = w.own_line(&team);
        let implement = w.task(&team, Kind::Implement, Some(&line));
        let blind_task = w.work().add_task(&team.tl, &team.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..w.new_task(&team, Kind::Review, "blind review") }).unwrap();
        let (worker_row, worker_caller) = w.worker(&team, &model("codex", None));
        let (blind_row, blind_caller) = w.blind_worker(&team, &blind_task, &model("claude", None));
        let _ = w.work().close_line(&team.tl, &line, "the line's handoff").unwrap();
        let a = w.merges().request(&team.tl, &line, "feat/x", &sha("a1")).unwrap();
        let other_line = w.line(&other, &w.remote);
        let _ = w.work().close_line(&other.tl, &other_line, "handoff").unwrap();
        let q = w.merges().request(&other.tl, &other_line, "feat/x", &sha("q1")).unwrap();
        let (other_row, _) = w.worker(&other, &model("codex", None));
        let gate = w.task(&team, Kind::Gate, None);
        // X17, in a pass.
        w.pass();
        let finished = w.team("finished");
        let _ = w.work().finish_team(&finished.tl, &finished.intent, "what the team did").unwrap();
        w.n.set_life(&finished.lead.id, "closed", false);
        let ended_project = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "ended".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
        let ended_manager = w.n.put_agent(Role::Manager, &ended_project, None, &w.n.me, &model("claude", None));
        // Closed by the user at the project's try (0): X12 starts it no more until W6 raises
        // the try. A close of workriver's would be started again at the daemon's start.
        w.n.set_life(&ended_manager.id, "closed", true);
        w.n.raw().execute("UPDATE agent SET close_outcome = ?1 WHERE id = ?2", workriver::store::rusqlite::params![CLOSE_OUTCOME, worker_row.id.as_str()]).unwrap();
        let worker = (worker_row, worker_caller);
        workriver::agents::record_harnesses(w.n.b, &w.n.me, &workriver::dev::seed::harnesses(&[], Path::new(EXE)).unwrap()).unwrap();
        extra(&w, &team, &worker);
        let (worker_row, worker_caller) = worker;
        // A daemon starts the manager and the teamleads again at its start, each with a new
        // generation and the token pair it issues for it: [`served`] takes each agent's token
        // once it settled.
        let agents = vec![w.manager.id.clone(), team.lead.id.clone(), worker_row.id.clone(), blind_row.id.clone(), other_row.id.clone(), other.lead.id.clone()];
        let (manager, worker, blind, teamlead, other_worker, other_teamlead) = (String::new(), String::new(), String::new(), String::new(), String::new(), String::new());
        // The records copied whole into a directory of their own: the test's store keeps its
        // write connection, and a daemon opens a store no other writes.
        let dir = workriver_sidecar::testing::output_dir();
        let data = dir.path().join("data");
        node::here(&data, &data, 0);
        let from = workriver::store::rusqlite::Connection::open_with_flags(w.n.dir.path().join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        from.execute("VACUUM INTO ?1", [data.join("workriver.sqlite").to_str().unwrap()]).unwrap();
        let worker_id = worker_row.id.clone();
        Fx { _dir: dir, w, data, team, other, line, implement, blind_task, requests: vec![a, q], agents, manager, worker, worker_caller, blind, blind_caller, teamlead, gate, other_worker, other_teamlead, worker_id, finished, ended_project, ended_manager: ended_manager.id }
    }
}

/// A served directory of [`Fx`], and a signed-in page's session.
fn served() -> (Fx, Serve, String) {
    serve_fx(Fx::new())
}

/// `fx`'s directory served, each agent's token taken once it settled.
fn serve_fx(fx: Fx) -> (Fx, Serve, String) {
    let s = Serve::start(&fx.data);
    settled_fx(fx, s)
}

fn settled_fx(mut fx: Fx, s: Serve) -> (Fx, Serve, String) {
    let user = session(&s);
    let tokens: Vec<String> = fx.agents.iter().map(|id| settled(&s, &user, id, fx.w.n.row_of(id).generation)).collect();
    [fx.manager, fx.teamlead, fx.worker, fx.blind, fx.other_worker, fx.other_teamlead] = [tokens[0].clone(), tokens[1].clone(), tokens[2].clone(), tokens[3].clone(), tokens[4].clone(), tokens[5].clone()];
    (fx, s, user)
}

/// [`served`], with each recorded working directory made first. The machine also creates
/// the project folders it uses when it starts managers and teamleads again.
fn served_up() -> (Fx, Serve, String) {
    serve_fx(with_dirs())
}

fn with_dirs() -> Fx {
    let fx = Fx::new();
    let copy = workriver::store::rusqlite::Connection::open_with_flags(fx.data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let dirs: Vec<String> = copy.prepare("SELECT dir FROM agent").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    for d in dirs {
        assert!(Path::new(&d).starts_with(std::env::temp_dir()) || Path::new(&d).starts_with(fx.w.n.dir.path()), "an agent's folder outside the test's own: {d}");
        std::fs::create_dir_all(d).unwrap();
    }
    fx
}

/// A terminal row needs no work. A restarted agent must have taken
/// everything the fixture left it before the test reads or writes.
fn settled(s: &Serve, user: &str, id: &AgentId, recorded: u32) -> String {
    let until = Instant::now() + workriver::agents::sidecars::Bounds::default().launch + Duration::from_secs(3);
    loop {
        let row = agent_row(s, user, id.as_str());
        let g = row["generation"].as_u64().unwrap();
        let state = row["state"].as_str().unwrap();
        let restarted = g > u64::from(recorded);
        if restarted { assert!(row["start_error"].is_null(), "agent {id} failed to restart: {}", row["start_error"]); }
        // M1 stops running managers and teamleads before X10 reclaims
        // them. Only a worker or a failed launch stays stopped then.
        let ended = state == "closed" || (state == "stopped" && (restarted || row["role"] == "worker" || row["start_error"].is_object()));
        if ended || (restarted && state == "idle" && row["waits"] == json!({"held": null, "waiting": 0})) {
            let c = workriver::store::rusqlite::Connection::open_with_flags(s.data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            return c.query_row("SELECT secret FROM token WHERE kind = 'agent' AND agent_id = ?1 AND generation = ?2 AND ended_at IS NULL ORDER BY created_at DESC LIMIT 1", workriver::store::rusqlite::params![id.as_str(), g as i64], |r| r.get(0))
                .unwrap_or_else(|e| panic!("no live token of generation {g} of {}: {e}", id.as_str()));
        }
        assert!(Instant::now() < until, "agent {id} did not settle: start {g}, {state}, waits {}", row["waits"]);
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn session(s: &Serve) -> String {
    let a = request(s.port, "POST", "/api/sign-in", &[], Some(&account::body()));
    ok(a)["token"].as_str().unwrap().to_string()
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

/// A list read once: all of it, in one answer that says nothing of going on (services.md 4.3).
fn whole(s: &Serve, path: &str, token: &str) -> Vec<Value> {
    let list = ok(get(s.port, path, token));
    assert!(list.get("next").is_none(), "{path}: {list}");
    list["items"].as_array().unwrap().clone()
}

/// `open` to-dos and `archived` ones more in project `p`, added (and archived) by the user:
/// their ids, the open ones first.
fn some_todos(s: &Serve, user: &str, p: &str, open: usize, archived: usize) -> Vec<String> {
    (0..open + archived)
        .map(|n| {
            let t = ok(post(s.port, &format!("/api/projects/{p}/todos"), user, &json!({"title": format!("to-do {n}")})))["todo"]["id"].as_str().unwrap().to_string();
            if n >= open {
                ok(post(s.port, &format!("/api/todos/{t}/archive"), user, &json!({})));
            }
            t
        })
        .collect()
}

fn ids(items: &[Value]) -> Vec<String> {
    items.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object().unwrap().keys().cloned().collect()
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

/// Every protected page route, as a request with no session.
fn every_route(fx: &Fx) -> Vec<(&'static str, String)> {
    let (p, i, t, m, a) = (fx.w.project.as_str(), fx.team.intent.as_str(), fx.implement.as_str(), fx.w.n.me.as_str(), fx.w.manager.id.as_str());
    let r = fx.w.remote.as_str();
    let (line, merge) = (fx.line.as_str(), fx.requests[0].as_str());
    let todo = TodoId::new();
    vec![
        ("GET", "/api/session".into()),
        ("GET", "/api/brief".into()),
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
        ("POST", format!("/api/projects/{p}/manager-machine")),
        ("POST", format!("/api/projects/{p}/start-again")),
        ("POST", format!("/api/repositories/{r}/edit")),
        ("POST", format!("/api/repositories/{r}/remove")),
        ("GET", "/api/machines".into()),
        ("POST", "/api/machines".into()),
        ("POST", format!("/api/machines/{m}/remove")),
        ("POST", format!("/api/machines/{m}/harnesses")),
        ("POST", format!("/api/machines/{m}/harnesses/codex/remove")),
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
        ("GET", format!("/api/projects/{p}/todos")),
        ("GET", format!("/api/projects/{p}/todos?state=archived")),
        ("POST", format!("/api/projects/{p}/todos")),
        ("GET", format!("/api/projects/{p}/put-off")),
        ("GET", format!("/api/projects/{p}/rules")),
        ("POST", format!("/api/projects/{p}/rules")),
        ("POST", format!("/api/projects/{p}/rules/propose")),
        ("POST", format!("/api/projects/{p}/schedules/propose")),
        ("POST", format!("/api/rules/{}/accept", workriver::ids::RulesId::new())),
        ("POST", format!("/api/rules/{}/decline", workriver::ids::RulesId::new())),
        ("GET", format!("/api/projects/{p}/schedules")),
        ("POST", format!("/api/projects/{p}/schedules")),
        ("GET", format!("/api/projects/{p}/schedules/first?at=08:00&zone=UTC")),
        ("GET", format!("/api/projects/{p}/schedules/{}", workriver::ids::ScheduleId::new())),
        ("GET", "/api/jobs".into()),
        ("POST", "/api/jobs/backup".into()),
        ("POST", "/api/jobs/folder".into()),
        ("POST", format!("/api/jobs/{}/edit", workriver::ids::JobId::new())),
        ("POST", format!("/api/jobs/{}/run", workriver::ids::JobId::new())),
        ("POST", format!("/api/jobs/{}/pause", workriver::ids::JobId::new())),
        ("POST", format!("/api/jobs/{}/resume", workriver::ids::JobId::new())),
        ("POST", format!("/api/jobs/{}/delete", workriver::ids::JobId::new())),
        ("POST", format!("/api/schedules/{}/accept", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/decline", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/edit", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/run", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/pause", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/resume", workriver::ids::ScheduleId::new())),
        ("POST", format!("/api/schedules/{}/delete", workriver::ids::ScheduleId::new())),
        ("POST", "/api/findings/together".into()),
        ("POST", "/api/findings/drop".into()),
        ("GET", format!("/api/todos/{todo}")),
        ("POST", format!("/api/todos/{todo}/edit")),
        ("POST", format!("/api/todos/{todo}/rank")),
        ("POST", format!("/api/todos/{todo}/archive")),
        ("POST", format!("/api/todos/{todo}/restore")),
        ("POST", format!("/api/todos/{todo}/start")),
        ("GET", format!("/api/agents?project={p}&state=live")),
        ("GET", format!("/api/agents/{a}")),
        ("GET", format!("/api/agents/{a}/output")),
        ("GET", format!("/api/agents/{a}/waiting")),
        ("GET", format!("/api/agents/{a}/processes")),
        ("GET", format!("/api/machines/{m}/processes")),
        ("GET", format!("/api/machines/{m}/load")),
        ("GET", format!("/api/chat?place=project:{p}")),
        ("POST", "/api/chat/read".into()),
        ("GET", format!("/api/messages?ids={i}")),
        ("GET", format!("/api/messages/{i}")),
        ("GET", format!("/api/chat?place=intent:{i}&around={i}")),
        ("GET", "/api/unread".into()),
        ("GET", format!("/api/attachments/{}", workriver::ids::AttachmentId::new())),
        ("GET", format!("/api/lines/{line}/diff")),
        ("GET", format!("/api/lines/{line}/whole")),
        ("GET", format!("/api/lines/{line}/code")),
        ("POST", format!("/api/intents/{i}/finish")),
        ("POST", format!("/api/intents/{i}/lines")),
        ("POST", format!("/api/lines/{line}/edit")),
        ("POST", format!("/api/lines/{line}/close")),
        ("POST", format!("/api/lines/{line}/drop")),
        ("POST", format!("/api/lines/{line}/reopen")),
        ("POST", format!("/api/intents/{i}/tasks")),
        ("POST", format!("/api/tasks/{t}/edit")),
        ("POST", format!("/api/tasks/{t}/assign")),
        ("POST", format!("/api/tasks/{t}/assign-new")),
        ("POST", format!("/api/tasks/{t}/drop")),
        ("POST", format!("/api/tasks/{t}/start")),
        ("POST", format!("/api/tasks/{t}/deliver")),
        ("POST", format!("/api/tasks/{t}/evidence")),
        ("POST", format!("/api/tasks/{t}/notes")),
        ("POST", format!("/api/tasks/{t}/commits")),
        ("POST", "/api/commits/unlink".into()),
        ("POST", format!("/api/findings/{}/decide", workriver::ids::FindingId::new())),
        ("POST", format!("/api/lines/{line}/merge-requests")),
        ("POST", format!("/api/merge-requests/{merge}/withdraw")),
        ("POST", format!("/api/merge-requests/{merge}/done")),
        ("POST", format!("/api/merge-requests/{merge}/failed")),
        ("POST", format!("/api/intents/{i}/agents")),
        ("POST", format!("/api/agents/{a}/stop")),
        ("POST", format!("/api/agents/{a}/close")),
        ("POST", format!("/api/agents/{a}/resume")),
        ("GET", "/api/changes".into()),
        ("POST", format!("/api/tasks/{}/answer", fx.gate.as_str())),
        ("POST", "/api/chat/post".into()),
        ("POST", format!("/api/messages/{}/take-back", workriver::ids::ApprovalId::new())),
        ("GET", format!("/api/approvals/{}", workriver::ids::ApprovalId::new())),
        ("GET", format!("/api/approvals/{}/request", workriver::ids::ApprovalId::new())),
        ("POST", format!("/api/approvals/{}/answer", workriver::ids::ApprovalId::new())),
        ("POST", format!("/api/machines/{}/sweep", fx.w.here.me.as_str())),
        ("GET", format!("/api/inputs/{}", workriver::ids::InputId::new())),
        ("GET", "/api/needs".into()),
        ("GET", format!("/api/names?project={p}&names=i1")),
    ]
}

#[test]
fn no_session_no_answer() {
    let (fx, s, user) = served();
    assert_eq!(ok(get(s.port, "/api/session", &user))["user"], json!(true));
    for (method, path) in every_route(&fx) {
        let a = request(s.port, method, &path, &[], if method == "POST" { Some("{}") } else { None });
        assert_eq!(a.status, 401, "{method} {path}: {}", a.body);
        assert_eq!(a.json()["refused"]["kind"], json!("not_authenticated"), "{method} {path}");
    }
    assert_eq!(request(s.port, "GET", "/", &[], None).status, 200);
    assert_eq!(request(s.port, "POST", "/api/sign-in", &[], Some(&account::body())).status, 200);
}

#[test]
fn no_answer_sets_a_cookie_and_none_is_read() {
    let (fx, s, token) = served();
    let user = session(&s);
    // A cookie carrying a good token is nobody: only the header is read.
    for cookie in [format!("session={token}"), format!("workriver={user}"), token.clone()] {
        let a = request(s.port, "GET", "/api/session", &[("Cookie", &cookie)], None);
        assert_eq!(a.status, 401, "{cookie}");
    }
    let mut answers = vec![request(s.port, "GET", "/", &[], None), request(s.port, "POST", "/api/sign-in", &[], Some("{\"name\":\"case\",\"password\":\"wrong\"}"))];
    for (method, path) in every_route(&fx).into_iter().filter(|(m, p)| *m == "GET" && p != "/api/changes") {
        answers.push(request(s.port, method, &path, &[("Authorization", &format!("Bearer {token}"))], None));
    }
    answers.push(request(s.port, "POST", "/api/sign-in", &[], Some(&account::body())));
    for a in answers {
        assert!(a.header("set-cookie").is_none(), "{} {}", a.status, a.body);
    }
}

#[test]
fn a_signed_out_token_is_nobody() {
    let (_fx, s, token) = served();
    let out = ok(post(s.port, "/api/sign-out", &token, &json!({})));
    assert_eq!(out["signed_out"], json!(true));
    let a = get(s.port, "/api/session", &token);
    assert_eq!(a.status, 401);
}

#[test]
fn a_forwarded_port_signs_in_by_password() {
    let (_fx, s, _) = served();
    let forward = 50_123u16;
    // Through the forward the browser names its local port: the daemon answers any loopback
    // port in `Host`.
    let host = format!("127.0.0.1:{forward}");
    let a = request(s.port, "POST", "/api/sign-in", &[("Host", &host)], Some(&account::body()));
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
        request(s.port, "POST", "/api/sign-in", &origin, Some("{\"name\":\"case\",\"password\":\"wrong\"}")),
    ];
    for (method, path) in every_route(&fx).into_iter().filter(|(m, p)| *m == "GET" && p != "/api/changes") {
        answers.push(request(s.port, method, &path, &origin, None));
    }
    for a in answers {
        assert!(a.headers.iter().all(|(k, _)| !k.to_ascii_lowercase().starts_with("access-control-")), "{:?}", a.headers);
    }
}

#[test]
fn every_api_answer_names_the_build_the_stream_names() {
    // wire.md 3: a page of another build stops, from any answer or the
    // stream's first event; so every API answer, a refusal and an unknown route included,
    // names the one build. The page's own files do not.
    let (fx, s, user) = served();
    let build = Stream::open(s.port, &session(&s)).ok().unwrap().next().1["build"].as_str().unwrap().to_string();
    let bearer = format!("Bearer {user}");
    let mut answers = vec![
        request(s.port, "GET", "/api/no-such-route", &[("Authorization", bearer.as_str())], None),
        request(s.port, "GET", "/api", &[("Authorization", bearer.as_str())], None),
        request(s.port, "GET", "/api/session", &[], None),
        // The change stream refused: the page reads the build before it drops a session.
        request(s.port, "GET", "/api/changes", &[], None),
    ];
    for (method, path) in every_route(&fx).into_iter().filter(|(m, p)| *m == "GET" && p != "/api/changes") {
        answers.push(request(s.port, method, &path, &[("Authorization", bearer.as_str())], None));
    }
    for a in &answers {
        assert_eq!(a.header("x-workriver-build"), Some(build.as_str()), "{} {}", a.status, a.body);
    }
    assert!(answers.iter().any(|a| a.status >= 400) && answers.iter().any(|a| a.status == 200));
    assert_eq!(request(s.port, "GET", "/", &[], None).header("x-workriver-build"), None);
}

#[test]
fn status_reports_the_address_and_start_tag() {
    let (_fx, s, _) = served();
    let user = session(&s);
    let data = s.data.to_str().unwrap().to_string();
    let data = data.as_str();
    let (good, out, err) = run(&["status", "--data", data], &[]);
    assert!(good, "{err}");
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(keys(&v), BTreeSet::from(["address".to_string(), "instance".to_string(), "serving".to_string(), "starting".to_string()]));
    assert_eq!((v["serving"].clone(), v["starting"].clone()), (json!(true), json!(false)));
    assert_eq!(v["address"], json!(format!("http://127.0.0.1:{}/", s.port)));
    // The tag of this start: 16 bytes, in hex.
    let tag = v["instance"].as_str().unwrap();
    assert!(tag.len() == 32 && tag.bytes().all(|b| b.is_ascii_hexdigit()), "{tag}");
    assert!(!out.contains(&user) && !out.contains("#code="));
    drop(s);
    let (_, out, _) = run(&["status", "--data", data], &[]);
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!((v["serving"].clone(), v["starting"].clone(), v["address"].clone(), v["instance"].clone()), (json!(false), json!(false), Value::Null, Value::Null));
}

// --- rule 4: lists whole, a conversation in pages ---

#[test]
fn lists_are_whole_and_a_conversation_is_read_in_pages() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    // The sidebar in rank order, a rank's move read at once.
    for n in 0..4 {
        ok(post(s.port, &format!("/api/projects/{p}/intents"), &user, &json!({"title": format!("extra {n}"), "goal": "g"})));
    }
    let all = ids(&whole(&s, &format!("/api/projects/{p}/sidebar"), &user));
    let last = all.last().unwrap().clone();
    ok(post(s.port, &format!("/api/intents/{last}/rank"), &user, &json!({"rank": -100})));
    let moved = ids(&whole(&s, &format!("/api/projects/{p}/sidebar"), &user));
    assert_eq!((moved.len(), moved.first()), (all.len(), Some(&last)));
    // Every list route answers all its rows once, whatever is asked of a page.
    let i = fx.team.intent.as_str();
    some_todos(&s, &user, p, 3, 3);
    for path in [format!("/api/projects/{p}/sidebar"), format!("/api/projects/{p}/merges"), format!("/api/intents/{i}/tasks"), format!("/api/agents?project={p}&state=live"), format!("/api/projects/{p}/todos"), format!("/api/projects/{p}/todos?state=archived")] {
        let one = ids(&whole(&s, &path, &user));
        let unique: BTreeSet<_> = one.iter().collect();
        assert_eq!(unique.len(), one.len(), "{path}: {one:?}");
        assert!(!one.is_empty(), "{path}");
        let sep = if path.contains('?') { '&' } else { '?' };
        assert_eq!(ids(&whole(&s, &format!("{path}{sep}limit=1&after=zz"), &user)), one, "{path}");
    }
    ok(post(s.port, &format!("/api/intents/{}/abandon", all[0]), &user, &json!({})));
    ok(post(s.port, &format!("/api/intents/{}/abandon", all[1]), &user, &json!({})));
    let ended = ids(&whole(&s, &format!("/api/projects/{p}/intents?state=ended"), &user));
    assert_eq!(ended.iter().collect::<BTreeSet<_>>(), [&all[0], &all[1]].into_iter().collect());
    // A conversation, back from the newest, by its `older`.
    let mut texts = Vec::new();
    let mut before: Option<String> = None;
    loop {
        let url = match &before {
            Some(b) => format!("/api/chat?place=intent:{i}&limit=1&before={b}"),
            None => format!("/api/chat?place=intent:{i}&limit=1"),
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

/// A list is whole however long it is: past what were its pages' bounds (the ended intents and
/// the to-dos 50, the closed agents 50). A conversation's limit is clamped.
#[test]
fn lists_are_whole_past_any_bound_and_a_conversations_limit_is_clamped() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    for n in 0..55 {
        ok(post(s.port, &format!("/api/projects/{p}/intents"), &user, &json!({"title": format!("n{n}"), "goal": "g"})));
    }
    let all = ids(&whole(&s, &format!("/api/projects/{p}/sidebar"), &user));
    assert!(all.len() > 55);
    for id in &all[..55] {
        ok(post(s.port, &format!("/api/intents/{id}/abandon"), &user, &json!({})));
    }
    assert_eq!(whole(&s, &format!("/api/projects/{p}/intents?state=ended"), &user).len(), 55);
    some_todos(&s, &user, p, 55, 55);
    assert_eq!(whole(&s, &format!("/api/projects/{p}/todos"), &user).len(), 55);
    assert_eq!(whole(&s, &format!("/api/projects/{p}/todos?state=archived"), &user).len(), 55);
    let path = format!("/api/chat?place=project:{p}");
    assert_eq!(ok(get(s.port, &format!("{path}&limit=0"), &user))["messages"].as_array().unwrap().len(), 1, "0 is 1");
    assert!(ok(get(s.port, &format!("{path}&limit=100000"), &user))["messages"].as_array().unwrap().len() <= 200);
    let bad = get(s.port, &format!("{path}&limit=many"), &user);
    assert_eq!((bad.status, bad.code().as_str()), (422, "http.bad_limit"));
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
    assert!(first["build"].as_str().is_some_and(|b| !b.is_empty()), "{first}");
    assert_eq!(first.as_object().unwrap().len(), 2, "the first event names the stream and the build alone: {first}");
    // A commit right after the first event is noticed.
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &user, &json!({"title": "renamed"})));
    let notice = stream.change("projects");
    assert_eq!(keys(&notice), BTreeSet::from(["kinds".to_string()]), "a notice carries the kinds alone");
}

/// W2: whether a merge needs the user's yes is changed by a page's session alone, to one of two words.
#[test]
fn the_user_alone_turns_whether_a_merge_needs_their_yes() {
    let (fx, s, user) = served();
    let path = format!("/api/projects/{}/edit", fx.w.project.as_str());
    let stored = || -> String {
        let c = workriver::store::rusqlite::Connection::open_with_flags(fx.data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        c.query_row("SELECT merge_yes FROM project WHERE id = ?1", [fx.w.project.as_str()], |r| r.get(0)).unwrap()
    };
    refused_but(&fx, &s, &user, &path, &json!({"merge_yes": "user"}), &["the user"], "W2");
    assert_eq!(stored(), "none");
    refused_in_state(post(s.port, &path, &user, &json!({"merge_yes": "teamlead"})), "one of user, none");
    for to in ["user", "none"] {
        ok(post(s.port, &path, &user, &json!({"merge_yes": to})));
        assert_eq!(stored(), to);
        for token in [&user, &fx.manager] {
            assert_eq!(ok(get(s.port, &format!("/api/projects/{}", fx.w.project), token))["project"]["merge_yes"], to, "the project says it");
        }
    }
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
        let a = parse(&Stream::open(s.port, token).err().expect("refused"));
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
    assert_eq!(r["params"]["row"], json!("R1"), "{r}");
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
fn store(fx: &Fx) -> workriver::store::rusqlite::Connection {
    let c = workriver::store::rusqlite::Connection::open(fx.data.join("workriver.sqlite")).unwrap();
    c.busy_timeout(Duration::from_secs(5)).unwrap();
    c
}

/// Posts through the entry give each channel's messages the next `pos`, a project's channel
/// as well as an intent's, and the store holds one message at a channel's `pos` (chat.md 3.1).
#[test]
fn a_channel_has_one_message_at_each_pos() {
    let (fx, s, _) = served();
    let c = store(&fx);
    let pos = |id: &Value| -> i64 { c.query_row("SELECT pos FROM message WHERE id = ?1", [id.as_str().unwrap()], |r| r.get(0)).unwrap() };
    for place in [format!("project:{}", fx.w.project), format!("intent:{}", fx.team.intent)] {
        // From the manager and to nobody: a message to an agent may bring a notice that it did not
        // take effect into the channel, between the two.
        let say = |text: &str| ok(post(s.port, "/api/chat/post", &fx.manager, &json!({"place": place, "text": text})))["message"]["id"].clone();
        let (one, two) = (say("one"), say("two"));
        assert_eq!(pos(&two), pos(&one) + 1, "{place}");
        let again = c.execute(
            "INSERT INTO message(id, created_at, project_id, intent_id, author, kind, text, pos)
             SELECT '0193ffff-0000-7000-8000-000000000001', created_at, project_id, intent_id, author, kind, 'again', pos FROM message WHERE id = ?1",
            [two.as_str().unwrap()],
        );
        let e = again.unwrap_err().to_string();
        assert!(e.contains("UNIQUE constraint failed: index 'message_pos'"), "{place}: {e}");
    }
}

/// An intent id that names no intent is a channel nobody may reach: a page of it and a read
/// position in it are refused as out of scope, as an intent not yet delegated is.
#[test]
fn a_channel_of_no_intent_is_out_of_scope() {
    let (_fx, s, user) = served();
    let place = format!("intent:{}", IntentId::new());
    let page = get(s.port, &format!("/api/chat?place={place}"), &user);
    let mark = post(s.port, "/api/chat/read", &user, &json!({"place": place, "upto": 1}));
    for a in [page, mark] {
        assert_eq!((a.status, a.code().as_str()), (403, "chat.out_of_scope"), "{}", a.body);
    }
}

/// An agent's credential that names an agent with no row binds nobody: 401, `access.no_such_agent`.
#[test]
fn a_credential_of_an_agent_with_no_row_is_nobody() {
    let (fx, s, _) = served();
    let path = format!("/api/chat?place=intent:{}", fx.team.intent);
    assert_eq!(get(s.port, &path, &fx.worker).status, 200);
    assert_eq!(store(&fx).execute("DELETE FROM agent WHERE id = ?1", [fx.worker_id.as_str()]).unwrap(), 1);
    let a = get(s.port, &path, &fx.worker);
    assert_eq!((a.status, a.code().as_str()), (401, "access.no_such_agent"), "{}", a.body);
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

/// A card's record is of one of the kinds the service posts (`RecordKind`): a stored kind
/// that is none of them is a broken store, never a message drawn without its card.
#[test]
fn a_card_of_a_kind_that_is_none_of_ours_is_a_broken_store() {
    let (fx, s, user) = served();
    let path = format!("/api/chat?place=intent:{}", fx.team.intent);
    assert_eq!(get(s.port, &path, &user).status, 200);
    let c = store(&fx);
    let changed = c.execute("UPDATE message SET record_kind = 'tasks' WHERE intent_id = ?1 AND record_kind = 'task'", [fx.team.intent.as_str()]).unwrap();
    assert!(changed > 0, "the intent's channel has a task's card");
    let a = get(s.port, &path, &user);
    assert_eq!((a.status, a.json()["refused"]["kind"].clone()), (500, json!("broken")), "{}", a.body);
}

#[test]
fn never_an_empty_list() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let c = store(&fx);
    c.execute_batch("DROP TABLE intent; DROP TABLE todo").unwrap();
    for path in [format!("/api/projects/{p}/sidebar"), format!("/api/projects/{p}/intents?state=ended"), format!("/api/projects/{p}/intents?state=under_way"), format!("/api/projects/{p}/merges"), format!("/api/projects/{p}/todos"), format!("/api/projects/{p}/todos?state=archived")] {
        let a = get(s.port, &path, &user);
        assert!(a.status >= 500, "{path}: {} {}", a.status, a.body);
        assert!(a.json().get("items").is_none(), "{path}: a failed read is not an empty list");
    }
}

#[test]
fn merges_are_by_rank_then_request() {
    let (fx, s, user) = served();
    // The first intent is ranked before the second: its request comes first.
    let p = fx.w.project.as_str();
    let got = whole(&s, &format!("/api/projects/{p}/merges"), &user);
    let want: Vec<String> = fx.requests.iter().map(|r| r.as_str().to_string()).collect();
    assert_eq!(ids(&got), want);
    for item in &got {
        for absent in ["queue_no", "merge", "with_turn"] {
            assert!(item.get(absent).is_none(), "{absent} in {item}");
        }
    }
    // What a request shows (page.md 6.1): its line's implementation tasks and its reviews, each
    // with its number, what it was started with and what it ran.
    let first = &got[0]["shows"];
    let ran = first["implementations"].as_array().unwrap();
    assert_eq!(ran.iter().map(|r| r["task"].as_str().unwrap()).collect::<Vec<_>>(), vec![fx.implement.as_str()]);
    assert_eq!(keys(&ran[0]), BTreeSet::from(["asked", "kind", "no", "ran_model", "task"].map(String::from)));
    assert!(ran[0]["no"].is_i64());
    // Rule 1: the response is R9's base alone, read whole by whoever reads R9 (the user and the
    // project's manager alike); a worker of that intent, a worker of another and a blind
    // reviewer are refused.
    assert_eq!(whole(&s, &format!("/api/projects/{p}/merges"), &fx.manager), got);
    for (who, token) in [("worker", &fx.worker), ("other intent's worker", &fx.other_worker), ("blind reviewer", &fx.blind)] {
        assert_eq!(get(s.port, &format!("/api/projects/{p}/merges"), token).status, 403, "{who}");
    }
}

// --- the shell ---

#[test]
fn the_page_is_served_and_an_unknown_path_is_the_page() {
    let (_fx, s, _) = served();
    let root = request(s.port, "GET", "/", &[], None);
    assert_eq!(root.status, 200);
    assert!(root.header("content-type").unwrap().starts_with("text/html"));
    let policy = root.header("content-security-policy").unwrap();
    for part in ["script-src 'self';", "connect-src 'self';", "frame-src 'none';", "frame-ancestors 'none'", "default-src 'self';"] {
        assert!(policy.contains(part), "{part} in {policy}");
    }
    assert!(!policy.split(';').any(|d| d.trim().starts_with("script-src") && d.contains("unsafe")), "no inline script: {policy}");
    for path in ["/projects/x/intents/y", "/a", "/next.html", "/sign-in"] {
        let a = request(s.port, "GET", path, &[], None);
        assert_eq!((a.status, a.body.as_str()), (200, root.body.as_str()), "{path}");
    }
    let a = request(s.port, "GET", "/api/nothing/here", &[], None);
    assert_eq!((a.status, a.code().as_str()), (404, "http.no_route"));
}

/// Every API answer carries a policy that makes it inert if it is ever a document: a JSON
/// answer, a refusal of the service's and of the framework's, and an attachment, which keeps its
/// sandbox beside it. The shell keeps its own policy alone.
#[test]
fn every_api_answer_has_a_policy_that_lets_nothing_load_or_frame_it() {
    let (fx, s, user) = served();
    const API: &str = "default-src 'none'; frame-ancestors 'none'";
    let i = fx.team.intent.as_str();
    let posted = ok(post_files(s.port, &user, &json!({"place": format!("intent:{i}"), "text": "a file"}), &[("shot.png", b"PNG-ish bytes")]));
    let file = &rows_of(&fx, posted["message"]["id"].as_str().unwrap())[0].0;
    for (what, a) in [
        ("a JSON answer", get(s.port, "/api/projects", &user)),
        ("a refusal", request(s.port, "GET", "/api/projects", &[], None)),
        ("the framework's refusal", request(s.port, "GET", "/api/nothing/here", &[], None)),
        ("a post's answer", posted_answer(s.port, &user, i)),
        // Refusals the guard makes itself, before any route: a Host not of this machine, a body too large.
        ("the guard's refusal of a Host", request(s.port, "GET", "/api/projects", &[("Host", "evil.example")], None)),
        ("the guard's refusal of a body", request(s.port, "GET", "/api/projects", &[("Content-Length", "99999999999")], None)),
    ] {
        if what.starts_with("the guard's") {
            assert!([403, 413].contains(&a.status), "{what}: {} {}", a.status, a.body);
        }
        assert_eq!(a.all("content-security-policy"), [API], "{what}: {}", a.status);
    }
    let a = get(s.port, &format!("/api/attachments/{file}"), &user);
    assert_eq!((a.status, a.all("content-security-policy")), (200, vec!["sandbox", API]));
    let shell = request(s.port, "GET", "/", &[], None).all("content-security-policy").into_iter().map(str::to_string).collect::<Vec<_>>();
    assert_eq!(shell.len(), 1);
    assert!(shell[0].contains("script-src 'self'"), "{shell:?}");
}

/// A post of a message's answer as it came.
fn posted_answer(port: u16, token: &str, intent: &str) -> Answer {
    let body = json!({"place": format!("intent:{intent}"), "text": "again"}).to_string();
    request(port, "POST", "/api/chat/post", &[("Authorization", &format!("Bearer {token}")), ("Content-Type", "application/json")], Some(&body))
}

#[test]
fn nothing_is_written_into_the_html() {
    let (_fx, s, token) = served();
    let before = request(s.port, "GET", "/", &[], None).body;
    let user = session(&s);
    let with = request(s.port, "GET", "/", &[("Authorization", &format!("Bearer {token}"))], None).body;
    assert_eq!(before, with, "the same bytes to everyone");
    let built = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../frontend/web/dist/next.html"));
    if !built.exists() {
        assert!(before.contains("not built"), "an unbuilt tree says so: {before}");
    }
    for secret in [user.as_str(), token.as_str()] {
        assert!(!before.contains(secret));
    }
    assert!(!before.contains("<script>"), "no inline script");
}

// --- writes ---

#[test]
fn each_write_of_w1_to_w17_answers_the_row_written() {
    // W13 asks the teamlead closed or stopped, or the team failed: the first team's teamlead
    // is closed by workriver, its close carried out, and nothing starts it before W13's request.
    let (fx, s, user) = serve_fx(Fx::with(|w, team, _| w.n.set_life(&team.lead.id, "closed", false)));
    let me = fx.w.n.me.as_str();
    // W1, W2, W5.
    let made = ok(post(s.port, "/api/projects", &user, &json!({"title": "two", "manager": {"harness": "claude"}, "lead": {"harness": "codex", "model": "m"}})));
    let p2 = made["project"]["id"].as_str().unwrap().to_string();
    assert_eq!((made["project"]["title"].clone(), made["project"]["lead"]["model"].clone()), (json!("two"), json!("m")));
    let edited = ok(post(s.port, &format!("/api/projects/{p2}/edit"), &user, &json!({"title": "2"})));
    assert_eq!(edited["project"]["title"], json!("2"));
    // W3: add, edit, remove.
    let r = ok(post(s.port, &format!("/api/projects/{p2}/repositories"), &user, &json!({"name": "web", "source": {"kind": "remote", "url": "https://example.org/web.git"}})));
    let rid = r["repository"]["id"].as_str().unwrap().to_string();
    assert_eq!((r["repository"]["name"].clone(), r["repository"]["source"]["url"].clone()), (json!("web"), json!("https://example.org/web.git")));
    let r = ok(post(s.port, &format!("/api/repositories/{rid}/edit"), &user, &json!({"source": {"kind": "local", "path": "/srv/web", "machine": me}})));
    assert_eq!((r["repository"]["source"]["kind"].clone(), r["repository"]["source"]["path"].clone()), (json!("local"), json!("/srv/web")));
    let r = ok(post(s.port, &format!("/api/repositories/{rid}/remove"), &user, &json!({})));
    assert_eq!(r["repository"]["state"], json!("removed"));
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
    // W13: the team's teamlead, started again by the intent's try. W17 is refused while the
    // team works, and done on the finished team.
    let a = ok(post(s.port, &format!("/api/intents/{}/start-again", fx.team.intent.as_str()), mc, &json!({})));
    assert_eq!((a["intent"]["id"].clone(), a["start_try"].is_i64()), (json!(fx.team.intent.as_str()), true));
    let a = post(s.port, &format!("/api/intents/{}/done", fx.team.intent.as_str()), mc, &json!({}));
    assert_eq!(a.code(), "work.team_not_finished");
    let fin = fx.finished.intent.as_str();
    let done = ok(post(s.port, &format!("/api/intents/{fin}/done"), mc, &json!({"note": "shipped"})));
    assert_eq!((done["intent"]["id"].clone(), done["intent"]["state"].clone(), done["intent"]["close_note"].clone()), (json!(fin), json!("done"), json!("shipped")));
    // W6: the ended project's manager is closed by the user and stayed closed through the
    // daemon's start (its own precondition, whatever runs on this machine); started again,
    // with its try, and the daemon claims its next generation.
    let ended = fx.ended_project.as_str();
    let manager_of_ended = |user: &str| ok(get(s.port, &format!("/api/agents/{}", fx.ended_manager.as_str()), user))["agent"].clone();
    let m = manager_of_ended(&user);
    assert_eq!((m["generation"].clone(), m["state"].clone()), (json!(1), json!("closed")), "the user's close of the manager stands: {m}");
    let a = ok(post(s.port, &format!("/api/projects/{ended}/start-again"), &user, &json!({})));
    assert_eq!((a["project"]["id"].clone(), a["start_try"].as_i64()), (json!(ended), Some(1)));
    let until = Instant::now() + Duration::from_secs(20);
    while manager_of_ended(&user)["generation"] != json!(2) {
        assert!(Instant::now() < until, "the manager was not started again: {}", manager_of_ended(&user));
        std::thread::sleep(Duration::from_millis(100));
    }
    // W5 last: an archived project.
    let archived = ok(post(s.port, &format!("/api/projects/{p2}/archive"), &user, &json!({})));
    assert_eq!(archived["project"]["state"], json!("archived"));
    // A write a manager has no row for is refused with its row: W1 is the user's.
    let a = post(s.port, "/api/projects", mc, &json!({"title": "t", "manager": {"harness": "c"}, "lead": {"harness": "c"}}));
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
    if parts.task_counts.is_some() {
        k.insert("task_counts".into());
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
    assert_eq!(keys(&as_user), BTreeSet::from(["intent", "lines", "merge_requests", "task_counts", "team"].map(String::from)));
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
    assert_eq!(keys(&as_user), BTreeSet::from(["manager", "project", "repositories"].map(String::from)));
    assert_eq!(get(s.port, &format!("/api/projects/{p}"), &fx.worker).status, 403);
    let repos = ok(get(s.port, &format!("/api/projects/{p}/repositories"), &fx.worker));
    assert_eq!(repos["items"], as_user["repositories"]);
    let manager = get(s.port, &format!("/api/projects/{p}"), &fx.manager);
    if manager.status == 200 {
        let m = manager.json();
        let parts = fx.w.n.b.read(|v| views::project(fx.w.n.b, v, &fx.w.mc, &workriver::agents::looks::Looks::default(), std::time::Instant::now(), &fx.w.project)).unwrap();
        assert_eq!(m.get("repositories").is_some(), parts.repositories.is_some());
    }
    // `tasks/{id}`: the user and a worker read R7; the blind reviewer its own task by R8,
    // and nothing else.
    let t = fx.blind_task.as_str();
    let full = ok(get(s.port, &format!("/api/tasks/{t}"), &user));
    let mine = ok(get(s.port, &format!("/api/tasks/{t}"), &fx.blind));
    let expected = fx.w.n.b.read(|v| workriver::work::show_task(fx.w.n.b, v, fx.w.n.others, &fx.blind_caller, &fx.blind_task)).unwrap();
    assert_eq!(mine["task"]["after"].as_array().unwrap().len(), expected.after.len());
    // All of its parts but who made it, which a blind worker is not told.
    let mut parts = keys(&full["task"]);
    assert!(parts.remove("made_by"));
    assert_eq!(keys(&mine["task"]), parts);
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
        (format!("/api/projects/{p}/intents?state=under_way"), [200, 200, 403, 403]),
        (format!("/api/projects/{p}/repositories"), [200, 200, 200, 403]),
        (format!("/api/projects/{p}/merges"), [200, 200, 403, 403]),
        (format!("/api/intents/{i}"), [200, 200, 200, 403]),
        (format!("/api/intents/{other}"), [200, 200, 403, 403]),
        // R8: a blind worker lists its one task (below).
        (format!("/api/intents/{i}/tasks"), [200, 200, 200, 200]),
        (format!("/api/tasks/{t}"), [200, 200, 200, 403]),
        (format!("/api/agents?project={p}&state=live"), [200, 200, 403, 403]),
        (format!("/api/agents?project={p}&intent={i}&state=live"), [200, 200, 200, 403]),
        (format!("/api/agents/{}", fx.w.manager.id.as_str()), [200, 200, 403, 403]),
        ("/api/session".into(), [200, 403, 403, 403]),
        // R15: the user's alone; R14 for a page around a message of the intent's channel.
        ("/api/unread".into(), [200, 403, 403, 403]),
        (format!("/api/unread?place=intent:{i}"), [200, 403, 403, 403]),
        (format!("/api/chat?place=intent:{i}&around={}", card_of(&fx, &fx.implement)), [200, 200, 200, 403]),
        // R29: the backup.
        ("/api/jobs".into(), [200, 403, 403, 403]),
        // R1: what waits for the user is the user's alone.
        ("/api/needs".into(), [200, 403, 403, 403]),
    ];
    let blind = ok(get(s.port, &format!("/api/intents/{i}/tasks"), &fx.blind));
    assert_eq!(ids(blind["items"].as_array().unwrap()), vec![fx.blind_task.as_str().to_string()], "R8: its one task");
    for (path, want) in rows {
        let got: Vec<u16> = [&user, &fx.manager, &fx.worker, &fx.blind].iter().map(|tok| get(s.port, &path, tok).status).collect();
        assert_eq!(got, want.to_vec(), "{path}");
    }
}


// --- the review's first round: rule 1, a part by its own row ---

/// The agent `id` as `token` reads it, or the status it was refused with.
fn agent_as(s: &Serve, id: &AgentId, token: &str) -> Result<Value, u16> {
    let a = get(s.port, &format!("/api/agents/{}", id.as_str()), token);
    if a.status == 200 { Ok(a.json()["agent"].clone()) } else { Err(a.status) }
}

#[test]
fn what_a_close_found_is_r19s_part_alone() {
    let (fx, s, user) = served();
    // Kept in the form written before `incomplete` was; served in the present one.
    let mut outcome: Value = serde_json::from_str(CLOSE_OUTCOME).unwrap();
    outcome["incomplete"] = json!([]);
    let full = agent_as(&s, &fx.worker_id, &user).unwrap();
    assert_eq!(full["close_outcome"], outcome, "R19: the user");
    assert_eq!(agent_as(&s, &fx.worker_id, &fx.teamlead).unwrap()["close_outcome"], outcome, "R19: the teamlead of its intent");
    let mut base = keys(&full);
    base.remove("close_outcome");
    assert!(base.remove("leftovers"), "R19: the user reads the previous run's leftovers");
    // R24's part, the user's stops and closes and what waits, is the user's alone too.
    assert!(base.remove("orders"), "the user reads its orders");
    assert!(base.remove("waits"), "the user reads what waits for it");
    for (who, token) in [("the worker itself", &fx.worker), ("the manager", &fx.manager)] {
        let a = agent_as(&s, &fx.worker_id, token).unwrap();
        assert_eq!(keys(&a), base, "{who}: R12 and no more");
        assert!(!a.to_string().contains("4242") && !a.to_string().contains("wr-marker"), "{who}: {a}");
    }
    for token in [&fx.other_worker, &fx.blind] {
        assert_eq!(agent_as(&s, &fx.worker_id, token), Err(403));
    }
    // The list: the same part, by the same row.
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    let listed = |token: &str| {
        let page = ok(get(s.port, &format!("/api/agents?project={p}&intent={i}&state=live"), token));
        page["items"].as_array().unwrap().iter().find(|a| a["id"] == json!(fx.worker_id.as_str())).cloned().expect("the worker is listed")
    };
    assert_eq!(listed(&user)["close_outcome"], outcome);
    assert_eq!(keys(&listed(&fx.worker)), base);
}

#[test]
fn a_close_outcome_that_cannot_be_read_is_a_broken_store() {
    let (fx, s, user) = served();
    let path = format!("/api/agents/{}", fx.worker_id.as_str());
    assert!(ok(get(s.port, &path, &user))["agent"]["close_outcome"].is_object());
    for damaged in ["incomplete record", r#"{"ended": [], "alive": []}"#, r#"{"ended": [{"pid": "x"}], "alive": [], "unverifiable": []}"#] {
        assert_eq!(store(&fx).execute("UPDATE agent SET close_outcome = ?2 WHERE id = ?1", [fx.worker_id.as_str(), damaged]).unwrap(), 1);
        let a = get(s.port, &path, &user);
        assert_eq!((a.status, a.json()["refused"]["kind"].clone()), (500, json!("broken")), "{damaged}: {}", a.body);
        // R12 alone does not read the part, so it is not refused for it.
        assert_eq!(get(s.port, &path, &fx.worker).status, 200, "{damaged}");
    }
}

#[test]
fn each_part_by_its_row_for_four_callers() {
    let (fx, s, user) = served();
    let i = &fx.team.intent;
    // (who, token, reads the first intent, reads its worker's leftovers)
    let callers = [("the user", user.as_str(), true, true), ("a worker of the intent", fx.worker.as_str(), true, false), ("a worker of another intent", fx.other_worker.as_str(), false, false), ("a blind reviewer", fx.blind.as_str(), false, false)];
    let whole = ok(get(s.port, &format!("/api/intents/{}", i.as_str()), &user));
    let agent = agent_as(&s, &fx.worker_id, &user).unwrap();
    for (who, token, intent, leftovers) in callers {
        // `intents/{id}`: R4 with R5, R6, R7 and R9 as parts.
        let a = get(s.port, &format!("/api/intents/{}", i.as_str()), token);
        if intent {
            let got = a.json();
            let caller = if token == user { &fx.w.user } else { &fx.worker_caller };
            assert_eq!(keys(&got), intent_parts(&fx, caller, i), "{who}");
            for k in keys(&got) {
                assert_eq!(got[&k], whole[&k], "{who}: {k}");
            }
        } else {
            assert_eq!(a.status, 403, "{who}: {}", a.body);
        }
        // `agents/{id}`: R12, with R19's part.
        match agent_as(&s, &fx.worker_id, token) {
            Ok(a) => {
                assert!(intent, "{who} reads the agent");
                assert_eq!(a.get("close_outcome").is_some(), leftovers, "{who}");
                for k in keys(&a) {
                    assert_eq!(a[&k], agent[&k], "{who}: {k}");
                }
            }
            Err(status) => assert!(!intent && status == 403, "{who}: {status}"),
        }
        // `machines`: R3, with its harness rows; the user's answer, its harnesses' expired
        // sign-ins too ("needs you"'s, R1).
        let m = get(s.port, "/api/machines", token);
        if m.status == 200 {
            let m = m.json();
            let this = m["items"].as_array().unwrap().iter().find(|x| x["id"] == json!(fx.w.n.me.as_str())).cloned().expect("this machine");
            assert_eq!(m.get("socket").is_some(), token == user, "{who}");
            let mut expected = BTreeSet::from(["harnesses", "id", "name", "state", "version", "connected", "ever_connected", "heard_at_ms"].map(String::from));
            if token == user {
                expected.extend(["sign_in", "data"].map(String::from));
            }
            assert_eq!(keys(&this), expected, "{who}");
            // The harnesses recorded by X13, as the store holds them.
            let found: BTreeSet<String> = this["harnesses"].as_array().unwrap().iter().map(|x| x["harness"].as_str().unwrap().to_string()).collect();
            let held: BTreeSet<String> = store(&fx).prepare("SELECT harness FROM machine_harness WHERE machine_id = ?1").unwrap().query_map([fx.w.n.me.as_str()], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            assert!(!held.is_empty() && found == held, "{who}: {this}");
        } else {
            assert_eq!(m.status, 403, "{who}: R3 is not a blind reviewer's");
            assert_eq!(token, fx.blind, "{who}");
        }
        // A gate's card, in its thread: R14, with R7's task part.
        let card = card_of(&fx, &fx.gate);
        let a = get(s.port, &format!("/api/messages/{card}"), token);
        if intent {
            let got = a.json();
            assert_eq!(got["message"]["record"]["kind"], json!("task"), "{who}");
            let task = &got["records"]["tasks"][fx.gate.as_str()];
            assert_eq!((task["id"].clone(), task["kind"].clone(), task["state"].clone()), (json!(fx.gate.as_str()), json!("gate"), json!("waiting")), "{who}");
            let alone = ok(get(s.port, &format!("/api/tasks/{}", fx.gate.as_str()), token));
            for (k, v) in task.as_object().unwrap() {
                assert_eq!(v, &alone["task"][k], "{who}: {k}, the same as the task's own route");
            }
        } else {
            assert_eq!((a.status, a.json()["refused"]["params"]["row"].clone()), (403, json!("R14")), "{who}: {}", a.body);
        }
    }
    // The blind reviewer's own card carries its own task (R8), and no other.
    let own = ok(get(s.port, &format!("/api/messages/{}", card_of(&fx, &fx.blind_task)), &fx.blind));
    assert_eq!(own["records"]["tasks"].as_object().unwrap().keys().collect::<Vec<_>>(), [fx.blind_task.as_str()]);
}

/// A card whose message names a task that is not there is a broken store: the read fails
/// (500), it never shows the message as if it had no card.
#[test]
fn a_card_that_names_no_task_is_a_broken_store() {
    let (fx, s, user) = served();
    let card = card_of(&fx, &fx.gate);
    let path = format!("/api/messages/{card}");
    assert_eq!(get(s.port, &path, &user).status, 200);
    let gone = TaskId::new();
    assert_eq!(store(&fx).execute("UPDATE message SET record_id = ?1 WHERE id = ?2", [gone.as_str(), card.as_str()]).unwrap(), 1);
    let a = get(s.port, &path, &user);
    assert_eq!(a.status, 500, "{}", a.body);
}

/// A card whose record id does not parse is a broken store (500), for a task and for a to-do:
/// never the message with no card.
#[test]
fn a_card_whose_record_id_does_not_parse_is_a_broken_store() {
    let (fx, s, user) = served();
    let card = card_of(&fx, &fx.gate);
    let path = format!("/api/messages/{card}");
    for kind in ["task", "todo"] {
        assert_eq!(store(&fx).execute("UPDATE message SET record_kind = ?1, record_id = 'bad' WHERE id = ?2", [kind, card.as_str()]).unwrap(), 1);
        let a = get(s.port, &path, &user);
        assert_eq!(a.status, 500, "{kind}: {}", a.body);
    }
}

/// The card of task `t` in its thread, as chat holds it.
fn card_of(fx: &Fx, t: &TaskId) -> String {
    store(fx).query_row("SELECT id FROM message WHERE record_kind = 'task' AND record_id = ?1 ORDER BY created_at LIMIT 1", [t.as_str()], |r| r.get(0)).unwrap_or_else(|e| panic!("no card of task {}: {e}", t.as_str()))
}

#[test]
fn a_session_survives_a_restart() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    empty(&data);
    let first = Serve::start(&data);
    let page = session(&first);
    ok(get(first.port, "/api/session", &page));
    drop(first);
    let again = Serve::with_log(&data, &[], None).unwrap();
    assert_eq!(ok(get(again.port, "/api/session", &page))["user"], json!(true));
    ok(get(again.port, "/api/session", &session(&again)));
}

#[test]
fn logout_before_write_refuses() {
    let (fx, s, page) = served();
    ok(post(s.port, "/api/sign-out", &page, &json!({})));
    let a = post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &page, &json!({"title": "late"}));
    assert_eq!(a.status, 401, "{}", a.body);
}

// --- the change stream ---

/// Whether the stream ends (its last chunk, or the connection) by the deadline.
fn ends(stream: &mut Stream, until: Instant) -> bool {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() { return false }
        stream.reader.get_ref().set_read_timeout(Some(left)).unwrap();
        let mut line = String::new();
        match stream.reader.read_line(&mut line) {
            Ok(0) => return true,
            Ok(_) if line == "0\r\n" => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

#[test]
fn a_session_that_ends_ends_its_streams() {
    let (fx, s, user) = served();
    let (a, b) = (session(&s), session(&s));
    let mut sa = Stream::open(s.port, &a).ok().unwrap();
    sa.next();
    let mut sb = Stream::open(s.port, &b).ok().unwrap();
    sb.next();
    ok(post(s.port, "/api/sign-out", &a, &json!({})));
    assert!(ends(&mut sa, Instant::now() + Duration::from_secs(5)), "the signed-out session's stream goes on");
    drain(&mut sb, Duration::from_millis(500));
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &user, &json!({"title": "b"})));
    let got = drain(&mut sb, Duration::from_millis(1500));
    assert!(got.iter().any(|n| n["kinds"].as_array().unwrap().contains(&json!("projects"))), "another session's stream stays: {got:?}");
}

// --- rule 4: positions ---

#[test]
fn a_position_is_of_its_place_and_its_reading() {
    let (fx, s, user) = served();
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    let bad = |path: String| {
        let a = get(s.port, &path, &user);
        assert_eq!((a.status, a.code().as_str()), (422, "position.invalid"), "{path}: {}", a.body);
    };
    // A conversation's: of that place and that thread.
    let older = ok(get(s.port, &format!("/api/chat?place=project:{p}&limit=1"), &user))["older"].as_str().map(str::to_string);
    if let Some(older) = older {
        bad(format!("/api/chat?place=intent:{i}&before={older}"));
        bad(format!("/api/chat?place=project:{p}&root={}&before={older}", card_of(&fx, &fx.gate)));
    }
    // Bytes that are no position: never a restart, never a panic.
    let long = "ab".repeat(5000);
    for junk in ["%C3%A4%C3%A4", "%E2%82%AC%E2%82%AC%E2%82%AC", "zz", "0", "", long.as_str()] {
        bad(format!("/api/chat?place=project:{p}&before={junk}"));
    }
}

/// The text of a position as a client could make it: its list, its place and a key, well
/// formed, never given by the service.
fn forged(list: &str, place: &str, key: Value) -> String {
    json!([list, place, key]).to_string().bytes().map(|b| format!("{b:02x}")).collect()
}

/// A position is only one the service gave: one made by a client, however well formed and
/// whatever row it names, is the invalid-position refusal, never a page that skips rows or
/// says it is the end.
#[test]
fn a_position_the_service_did_not_give_is_refused() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    // Made two ways: the text alone, and the text with a tag of the right length that the
    // service did not make.
    let bad = |path: String| {
        for path in [path.clone(), format!("{path}{}", "00".repeat(16))] {
            let a = get(s.port, &path, &user);
            assert_eq!((a.status, a.code().as_str()), (422, "position.invalid"), "{path}: {}", a.body);
        }
    };
    // A conversation's, of its place, at the oldest message there is.
    let cursor: String = "p|1".bytes().map(|b| format!("{b:02x}")).collect();
    bad(format!("/api/chat?place=project:{p}&before={}", forged("chat", &format!("project:{p}|"), json!(cursor))));
    // The positions it gave still go on.
    let page = ok(get(s.port, &format!("/api/chat?place=project:{p}&limit=1"), &user));
    if let Some(older) = page["older"].as_str() {
        assert_eq!(get(s.port, &format!("/api/chat?place=project:{p}&before={older}"), &user).status, 200);
    }
}

#[test]
fn live_and_closed_agents_are_read_apart_and_whole() {
    let fx = Fx::with(|w, team, _| {
        for _ in 0..60 {
            let a = w.n.put_agent(Role::Worker, &w.project, Some(&team.intent), &w.n.me, &model("codex", None));
            w.n.set_life(&a.id, "closed", false);
        }
    });
    let (fx, s, user) = serve_fx(fx);
    let p = fx.w.project.as_str();
    let live = ok(get(s.port, &format!("/api/agents?project={p}&state=live"), &user));
    let items = live["items"].as_array().unwrap();
    assert!(items.iter().all(|a| a["state"] != json!("closed")), "{live}");
    assert!(ids(items).contains(&fx.worker_id.as_str().to_string()));
    assert!(live.get("next").is_none());
    let all = whole(&s, &format!("/api/agents?project={p}&state=closed"), &user);
    assert!(all.len() >= 60 && all.iter().all(|a| a["state"] == json!("closed")), "{}", all.len());
    let a = get(s.port, &format!("/api/agents?project={p}"), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "http.bad_state"));
}

#[test]
fn an_intents_tasks_come_whole_with_every_nested_list() {
    let made = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, (worker, wc)| {
        let t = w.task(team, Kind::Implement, None);
        let _ = w.work().assign(&team.tl, &t, &worker.id).unwrap();
        let _ = w.work().start_task(wc, &t).unwrap();
        for n in 0..51 {
            w.work().add_evidence(wc, &t, &format!("check {n}"), "1 passed", None).unwrap();
            w.work().add_note(wc, &t, &format!("note {n}")).unwrap();
        }
        let r = w.work().add_task(&team.tl, &team.intent, &NewTask { reviews: Some(t.clone()), ..w.new_task(&team, Kind::Review, "review") }).unwrap();
        let _ = w.work().assign(&team.tl, &r, &worker.id).unwrap();
        let _ = w.work().start_task(wc, &r).unwrap();
        let findings = (0..51).map(|n| finding(Level::P3, &format!("finding {n}"))).collect();
        let _ = w.work().deliver(wc, &r, &Delivery { outputs: vec!["found".into()], findings, reviewed_sha: Some(sha("abc")) }).unwrap();
        for _ in 0..500 {
            w.task(team, Kind::Implement, None);
        }
        *made.borrow_mut() = Some((t, r));
    });
    let (t, r) = made.into_inner().unwrap();
    let (fx, s, user) = serve_fx(fx);
    let i = fx.team.intent.as_str();
    let all = whole(&s, &format!("/api/intents/{i}/tasks"), &user);
    assert!(all.len() > 500 && ids(&all).iter().collect::<BTreeSet<_>>().len() == all.len());
    // Each nested list whole, in the task's own route; the list carries none of them.
    for (task, list) in [(&t, "evidence"), (&t, "notes"), (&r, "findings")] {
        let d = ok(get(s.port, &format!("/api/tasks/{}", task.as_str()), &user));
        let part = d["task"][list].as_array().unwrap();
        assert_eq!(ids(part).iter().collect::<BTreeSet<_>>().len(), 51, "{list}");
        let listed = all.iter().find(|x| x["id"] == json!(task.as_str())).unwrap();
        assert!(listed.get(list).is_none(), "{list}");
    }
}

#[test]
fn an_intents_task_list_carries_its_rows_and_none_of_the_details_keys() {
    // wire.md 4, page.md 14.1: the flow alone names the task under review, and only
    // for a reader who can see it. The common fields agree with `tasks/{id}`.
    let (fx, s, user) = served();
    let i = fx.team.intent.as_str();
    let row: BTreeSet<String> = ["id", "intent", "no", "line", "kind", "title", "state", "agent", "blind", "after"].map(String::from).into();
    for (who, token, subject) in [("the user", &user, Some(&fx.implement)), ("a blind worker", &fx.blind, None)] {
        let listed = ok(get(s.port, &format!("/api/intents/{i}/tasks"), token));
        let items = listed["items"].as_array().unwrap();
        assert!(items.iter().any(|item| item["id"] == fx.blind_task.as_str()), "{who}");
        for item in items {
            // A review's or a gate's own kind is in its row; the others have no such key.
            let mut here = row.clone();
            if item["kind"] == "review" || item["kind"] == "gate" { here.insert("subkind".into()); }
            let mut expected = here.clone();
            if let Some(source) = subject.filter(|_| item["id"] == fx.blind_task.as_str()) {
                expected.insert("review_of".into());
                assert_eq!(item["review_of"], source.as_str(), "{who}");
            }
            assert_eq!(keys(item), expected, "{who}");
            let detail = ok(get(s.port, &format!("/api/tasks/{}", item["id"].as_str().unwrap()), token));
            assert!(detail["task"].get("review_of").is_none(), "{who}");
            let its_own: BTreeSet<String> = keys(&detail["task"]).difference(&here).cloned().collect();
            assert!(its_own.contains("text") && its_own.contains("findings") && its_own.contains("delivery_note"), "{who}: {its_own:?}");
            assert!(keys(item).is_disjoint(&its_own), "{who}");
            for k in &here {
                assert_eq!(item[k], detail["task"][k], "{who}: {k}");
            }
        }
    }
}

// --- writes ---

#[test]
fn w24_marks_the_place_read() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let i = fx.team.intent.as_str();
    let page = ok(get(s.port, &format!("/api/chat?place=intent:{i}"), &user));
    let top = page["messages"].as_array().unwrap().iter().filter_map(|m| m["pos"].as_i64()).max().expect("a placed message in the intent's channel");
    assert!(top > 1);
    let upto = || store(&fx).query_row("SELECT upto FROM chat_read WHERE project_id = ?1 AND intent_id = ?2 AND thread_root = ''", [p, i], |r| r.get::<_, i64>(0)).ok();
    let mark = |n: i64| post(s.port, "/api/chat/read", &user, &json!({"place": format!("intent:{i}"), "upto": n}));
    let a = mark(top);
    assert_eq!(a.status, 200, "{}", a.body);
    assert_eq!(upto(), Some(top), "read back");
    // A lower mark leaves it where it is.
    ok(mark(top - 1));
    assert_eq!(upto(), Some(top));
}

#[test]
fn a_written_row_is_answered_written_when_it_cannot_be_read_back() {
    let (fx, s, user) = served();
    // Another machine's row that cannot be read: the reply of W7 reads only the one written.
    node::store::broken_machine(&store(&fx), &workriver_unit::new_id());
    let other = workriver::ids::MachineId::parse(&workriver_unit::new_id()).unwrap();
    let m = ok(post(s.port, "/api/machines", &user, &json!({"id": other.as_str(), "name": "far"})));
    assert_eq!(m["machine"]["id"], json!(other.as_str()));
    // W2 reads the project before it writes. Corrupt its state on that write so the
    // committed title remains, but R2 cannot decode the project for the receipt.
    let p = fx.w.project.as_str();
    let c = store(&fx);
    c.execute_batch(
        "CREATE TRIGGER break_project_read AFTER UPDATE OF title ON project
         BEGIN UPDATE project SET state = 'unreadable' WHERE id = NEW.id; END;",
    ).unwrap();
    let a = post(s.port, &format!("/api/projects/{p}/edit"), &user, &json!({"title": "written"}));
    assert_eq!(a.status, 200, "after the commit, never a failure: {}", a.body);
    assert_eq!(a.json(), json!({
        "written": {"project": p},
        "not_read": {"refused": {
            "kind": "broken", "code": "broken", "params": {},
            "message": "the store is not in a state this service can use"
        }}
    }));
    assert_eq!(store(&fx).query_row("SELECT title FROM project WHERE id = ?1", [p], |r| r.get::<_, String>(0)).unwrap(), "written");
}

// --- the listener ---

#[test]
fn every_refusal_leaves_in_the_apis_shape() {
    let (_fx, s, user) = served();
    let bearer = format!("Bearer {user}");
    let a = request(s.port, "DELETE", "/api/projects", &[("Authorization", &bearer)], None);
    assert_eq!((a.status, a.code().as_str()), (405, "http.method_not_allowed"), "{}", a.body);
    assert!(a.header("allow").is_some());
    // A body larger than the bound, refused on its length before it is read.
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    write!(c, "POST /api/projects HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", s.port, 8 << 20).unwrap();
    let mut raw = Vec::new();
    let _ = c.read_to_end(&mut raw);
    let a = parse(&raw);
    assert_eq!((a.status, a.code().as_str()), (413, "http.body_too_large"));
    // A path segment that does not decode.
    let a = get(s.port, "/api/intents/%FF%FE", &user);
    assert!(a.status >= 400 && a.json()["refused"]["code"].is_string(), "{} {}", a.status, a.body);
}

#[test]
fn a_head_that_does_not_come_is_not_waited_for() {
    let (_fx, s, _) = served();
    let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.write_all(b"GET /api/session HTTP/1.1\r\nHost: 127.0.0.1\r\n").unwrap();
    c.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let started = Instant::now();
    let mut raw = Vec::new();
    let _ = c.read_to_end(&mut raw);
    assert!(started.elapsed() < Duration::from_secs(25), "the connection was held {:?}", started.elapsed());
}


// --- A3a: chat's reads ---

/// The first team's teamlead writes `n` messages to the user in its intent's channel, and a
/// reply to the user in the last one's thread, before the records are copied.
fn to_the_user(n: usize) -> Fx {
    Fx::with(move |w, team, _| {
        w.n.b
            .write(|u| -> Result<(), workriver::access::Error> {
                let v = <workriver::store::Sqlite as Backend>::view(u);
                let scope = workriver::access::chat::scope(&team.tl.principal(v)?)?;
                let channel = workriver_chat::Channel::Intent(team.intent.clone());
                let mut last = None;
                for k in 1..=n {
                    last = Some(w.n.chat.post_quiet(u, &scope, workriver_chat::Place::main(channel.clone()), &format!("for the user {k}"), workriver_chat::Quiet::Human, None, None)?);
                }
                w.n.chat.post_quiet(u, &scope, workriver_chat::Place::thread(channel, last.unwrap()), "to the user in a thread", workriver_chat::Quiet::Human, None, None)?;
                Ok(())
            })
            .unwrap();
    })
}

fn texts(items: &[Value]) -> Vec<String> {
    items.iter().map(|m| m["text"].as_str().unwrap().to_string()).collect()
}

/// A page around a message, forward to the end and catching up from `upto`, through the
/// entry: each position of its own list and conversation, a root with its reply count.
#[test]
fn a_conversation_is_read_around_and_forward_through_the_entry() {
    let (fx, s, user) = serve_fx(to_the_user(5));
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    let base = format!("/api/chat?place=intent:{i}");
    let newest = ok(get(s.port, &format!("{base}&limit=200"), &user));
    let all = newest["messages"].as_array().unwrap().clone();
    assert!(newest.get("newer").is_none(), "from the newest: the end");
    assert!(all.iter().all(|m| m["replies"].is_u64()), "every message of a main line is a root with its count: {all:?}");
    let third = all.iter().find(|m| m["text"] == json!("for the user 3")).unwrap()["id"].as_str().unwrap().to_string();
    let around = ok(get(s.port, &format!("{base}&around={third}&limit=3"), &user));
    assert_eq!(texts(around["messages"].as_array().unwrap()), ["for the user 2", "for the user 3", "for the user 4"]);
    // Forward from it, page after page, until an answer has no `newer`.
    let mut seen = texts(around["messages"].as_array().unwrap());
    let mut from = around["newer"].as_str().unwrap().to_string();
    loop {
        let page = ok(get(s.port, &format!("{base}&after={from}&limit=1"), &user));
        seen.extend(texts(page["messages"].as_array().unwrap()));
        match page.get("newer") {
            Some(n) => from = n.as_str().unwrap().to_string(),
            None => {
                from = page["upto"].as_str().unwrap().to_string();
                break;
            }
        }
    }
    // What the page from the newest held from there on, in its order (the daemon may have
    // written more since, after it).
    let from_second: Vec<String> = texts(&all).into_iter().skip_while(|t| t != "for the user 2").collect();
    assert_eq!(seen[..from_second.len()], from_second[..], "{seen:?}");
    // Caught up: nothing past `upto`, and it says so.
    let caught = ok(get(s.port, &format!("{base}&after={from}"), &user));
    assert!(caught["messages"].as_array().unwrap().is_empty() && caught.get("newer").is_none(), "{caught}");
    let upto = newest["upto"].as_str().unwrap();
    assert!(ok(get(s.port, &format!("{base}&after={upto}"), &user))["messages"].as_array().unwrap().is_empty());
    // A position read the other way, of another conversation, or two ways at once: refused.
    let older = ok(get(s.port, &format!("{base}&limit=1"), &user))["older"].as_str().unwrap().to_string();
    for (path, code) in [
        (format!("{base}&after={older}"), "position.invalid"),
        (format!("{base}&before={upto}"), "position.invalid"),
        (format!("/api/chat?place=project:{p}&after={upto}"), "position.invalid"),
        (format!("{base}&around={third}&before={older}"), "http.two_ways"),
        (format!("{base}&root={}&around={third}", card_of(&fx, &fx.gate)), "chat.no_such_message"),
        (format!("{base}&around=not-an-id"), "http.bad_id"),
    ] {
        let a = get(s.port, &path, &user);
        assert_eq!(a.code(), code, "{path}: {}", a.body);
    }
    // A worker of another intent may not read the place: R14.
    let a = get(s.port, &format!("{base}&around={third}"), &fx.other_worker);
    assert_eq!((a.status, a.json()["refused"]["params"]["row"].clone()), (403, json!("R14")), "{}", a.body);
}

/// The user's unread messages, as rows, through the entry: by conversation then `pos`, the
/// same however they are paged; for the user alone.
#[test]
fn the_unread_rows_are_read_through_the_entry() {
    let (fx, s, user) = serve_fx(to_the_user(5));
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    let whole = walk(&s, "/api/unread", &user, 200);
    let ours: Vec<String> = texts(&whole).into_iter().filter(|t| t.starts_with("for the user")).collect();
    assert_eq!(ours, (1..=5).map(|k| format!("for the user {k}")).collect::<Vec<_>>());
    assert_eq!(walk(&s, "/api/unread", &user, 1), whole, "pages of one");
    assert_eq!(texts(&walk(&s, &format!("/api/unread?place=intent:{i}"), &user, 2)), ours);
    assert_eq!(walk(&s, &format!("/api/unread?project={p}"), &user, 2), whole);
    // A position of another scope or list: refused.
    let next = ok(get(s.port, "/api/unread?limit=1", &user))["next"].as_str().expect("more than one row").to_string();
    for path in [format!("/api/unread?project={p}&after={next}"), format!("/api/unread?place=intent:{i}&after={next}"), format!("/api/chat?place=intent:{i}&after={next}")] {
        assert_eq!(get(s.port, &path, &user).code(), "position.invalid", "{path}");
    }
    // Read to its end, the place has none.
    let top = ok(get(s.port, &format!("/api/chat?place=intent:{i}"), &user))["messages"].as_array().unwrap().iter().filter_map(|m| m["pos"].as_i64()).max().unwrap();
    ok(post(s.port, "/api/chat/read", &user, &json!({"place": format!("intent:{i}"), "upto": top})));
    assert!(walk(&s, &format!("/api/unread?place=intent:{i}"), &user, 2).is_empty());
    // An agent is refused: R15.
    for token in [&fx.manager, &fx.worker] {
        let a = get(s.port, "/api/unread", token);
        assert_eq!((a.status, a.json()["refused"]["params"]["row"].clone()), (403, json!("R15")), "{}", a.body);
    }
    // Two scopes at once: refused.
    assert_eq!(get(s.port, &format!("/api/unread?place=intent:{i}&project={p}"), &user).code(), "http.two_scopes");
}

/// `alone`, a message read on its own, with what `m`, the same one in a page, says of its replies.
fn as_in_a_page(alone: &mut Value, m: &Value) {
    for (k, v) in m.as_object().unwrap().iter().filter(|(k, _)| k.starts_with("replies")) {
        alone[k] = v.clone();
    }
}

/// Rule 1 for A3a's pages: around a card and forward from it, the same object read as the
/// user, a worker of the intent, a worker of another intent and a blind reviewer; each
/// message's parts as `messages/{id}` gives them to that caller. The unread rows are the
/// user's alone, each the message as the user reads it.
#[test]
fn a3a_pages_are_read_part_by_part_by_each_principal() {
    let (fx, s, user) = serve_fx(to_the_user(3));
    let i = fx.team.intent.as_str();
    let card = card_of(&fx, &fx.implement);
    // Six: the page reaches the gate's card past W12's notice, the channel's first message.
    let around = format!("/api/chat?place=intent:{i}&around={card}&limit=6");
    let one = |token: &str, id: &str| ok(get(s.port, &format!("/api/messages/{id}"), token))["message"].clone();
    for token in [&user, &fx.worker] {
        let page = ok(get(s.port, &around, token));
        let messages = page["messages"].as_array().unwrap();
        assert!(messages.iter().any(|m| m["id"] == json!(card) && m["record"]["id"] == json!(fx.implement.as_str())), "{page}");
        assert_eq!(page["records"]["tasks"][fx.implement.as_str()]["id"], json!(fx.implement.as_str()), "{page}");
        let after = ok(get(s.port, &format!("/api/chat?place=intent:{i}&after={}", page["newer"].as_str().unwrap()), token));
        for m in messages.iter().chain(after["messages"].as_array().unwrap()) {
            let mut alone = one(token, m["id"].as_str().unwrap());
            // What a root says of its replies is a page's, never one message's (chat.md 4).
            as_in_a_page(&mut alone, m);
            assert_eq!(m, &alone, "a message of a page is the message read alone");
        }
    }
    // Only the worker gets the reply head. Only the user gets R24's delivery
    // outcome (page.md 21.2 rule 1); no card carries a gate's answers.
    let (of_user, of_worker) = (ok(get(s.port, &around, &user)), ok(get(s.port, &around, &fx.worker)));
    assert_eq!(of_user["records"], of_worker["records"]);
    let (mut users, mut workers) = (of_user["messages"].clone(), of_worker["messages"].clone());
    let delivered = users.as_array_mut().unwrap().iter_mut().filter_map(|m| m.as_object_mut().unwrap().remove("delivery")).count();
    assert!(delivered > 0, "the page holds a message sent to an agent");
    assert!(workers.as_array().unwrap().iter().all(|m| m.get("delivery").is_none()));
    let mut gates = 0;
    for (u, w) in users.as_array().unwrap().iter().zip(workers.as_array_mut().unwrap()) {
        assert!(u.get("head").is_none());
        let head = w.as_object_mut().unwrap().remove("head").unwrap();
        assert!(head.as_str().unwrap().contains(&format!(" · message {} · ", w["id"].as_str().unwrap())));
        let task = &of_user["records"]["tasks"][u["record"]["id"].as_str().unwrap_or_default()];
        if task["kind"] == json!("gate") {
            gates += 1;
            assert!(task.get("answers").is_none(), "{u}");
        }
    }
    assert_eq!(gates, 1, "the page holds the gate's card");
    assert_eq!(users, workers, "the same parts for the user and the intent's worker");
    // Only the user is told that a thread has unread replies (chat.md 3.3), until they are read.
    let unread = |token: &str| -> Vec<(String, Value)> {
        let page = ok(get(s.port, &format!("/api/chat?place=intent:{i}&limit=200"), token));
        page["messages"].as_array().unwrap().iter().filter_map(|m| Some((m["text"].as_str()?.to_string(), m.get("replies_unread")?.clone()))).collect()
    };
    assert_eq!(unread(&user), [("for the user 3".to_string(), json!(true))]);
    assert!(unread(&fx.worker).is_empty());
    let reply = ok(get(s.port, "/api/unread", &user))["items"].as_array().unwrap().iter().find(|m| m["text"] == json!("to the user in a thread")).unwrap().clone();
    ok(post(s.port, "/api/chat/read", &user, &json!({"place": format!("intent:{i}"), "root": reply["place"]["root"], "upto": reply["pos"]})));
    assert!(unread(&user).is_empty());
    for token in [&fx.other_worker, &fx.blind] {
        let a = get(s.port, &around, token);
        assert_eq!((a.status, a.json()["refused"]["params"]["row"].clone()), (403, json!("R14")), "{}", a.body);
    }
    let rows = ok(get(s.port, &format!("/api/unread?place=intent:{i}"), &user));
    for m in rows["items"].as_array().unwrap() {
        let mut alone = one(&user, m["id"].as_str().unwrap());
        as_in_a_page(&mut alone, m);
        assert_eq!(m, &alone);
    }
    for token in [&fx.worker, &fx.other_worker, &fx.blind] {
        assert_eq!(get(s.port, &format!("/api/unread?place=intent:{i}"), token).status, 403);
    }
}

/// Four callers through the entry: the user, the intent's worker and the blind reviewer read
/// the reviewer's task card around it, and a message of another place or none is "no such
/// message"; the other intent's worker is refused as for a message that is not there. A
/// position is of its list, its place and its direction; the unread rows are the user's
/// alone, each as the single read gives it.
#[test]
fn four_callers_read_around_a_task_card_and_hold_positions_of_their_own_list() {
    let (fx, s, user) = serve_fx(to_the_user(4));
    let i = fx.team.intent.as_str();
    let own = card_of(&fx, &fx.blind_task);
    let elsewhere = card_of(&fx, &fx.gate);
    let missing = "0193a000-0000-7000-8000-00000000abcd";
    let base = format!("/api/chat?place=intent:{i}");
    let thread = format!("{base}&root={own}");
    for (who, allowed) in [(&user, true), (&fx.worker, true), (&fx.other_worker, false), (&fx.blind, true)] {
        let seen = get(s.port, &format!("{thread}&around={own}&limit=1"), who);
        if allowed {
            let body = ok(seen);
            let row = &body["messages"][0];
            assert_eq!(row["id"], own);
            assert_eq!(row["record"]["id"], fx.blind_task.as_str());
            assert_eq!(body["records"]["tasks"].as_object().unwrap().keys().collect::<Vec<_>>(), [fx.blind_task.as_str()]);
            for id in [&elsewhere, missing] {
                let no = get(s.port, &format!("{thread}&around={id}"), who);
                assert_eq!(no.code(), "chat.no_such_message");
            }
            let f = body["upto"].as_str().unwrap();
            for bad in [format!("{base}&after={f}"), format!("{thread}&before={f}"), format!("/api/unread?after={f}")] {
                let a = get(s.port, &bad, who);
                assert_eq!((a.status, a.code()), (422, "position.invalid".into()));
            }
        } else {
            let absent = get(s.port, &format!("{thread}&around={missing}"), who);
            assert_eq!((seen.status, seen.code()), (absent.status, absent.code()));
            assert_eq!(seen.status, 403);
        }
        let unread = get(s.port, &format!("/api/unread?place=intent:{i}&limit=1"), who);
        if who == &user {
            let b = ok(unread);
            let row = &b["items"][0];
            let single = ok(get(s.port, &format!("/api/messages/{}", row["id"].as_str().unwrap()), who));
            for k in ["id", "record", "author", "recipient", "text"] {
                assert_eq!(row[k], single["message"][k]);
            }
            let u = b["next"].as_str().unwrap();
            assert_eq!(get(s.port, &format!("{base}&after={u}"), who).code(), "position.invalid");
        } else {
            assert_eq!((unread.status, unread.json()["refused"]["params"]["row"].clone()), (403, json!("R15")));
        }
    }
    let n = ok(get(s.port, &format!("{base}&limit=1"), &user));
    let older = n["older"].as_str().unwrap();
    assert_eq!(get(s.port, &format!("{base}&after={older}"), &user).code(), "position.invalid");
}

// --- A6: to-dos and an intent's size ---

/// W18 and W18a, and R21's three reads: each write answers the row it wrote; the user and the
/// project's manager are allowed, every other principal refused with the row; outside its
/// state each is refused with the to-do's state.
#[test]
fn each_write_of_w18_and_w18a_answers_the_row_written() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let mc = fx.manager.as_str();
    let t = ok(post(s.port, &format!("/api/projects/{p}/todos"), mc, &json!({"title": "notes", "text": "a link", "size": "M"})))["todo"].clone();
    let id = t["id"].as_str().unwrap().to_string();
    assert_eq!((t["title"].clone(), t["text"].clone(), t["size"].clone(), t["state"].clone(), t["intent"].clone(), t["added_by"].clone(), t["project"].clone()), (json!("notes"), json!("a link"), json!("M"), json!("open"), Value::Null, json!({"kind": "agent", "agent": fx.w.manager.id.as_str()}), json!(p)));
    let by_user = ok(post(s.port, &format!("/api/projects/{p}/todos"), &user, &json!({"title": "second"})))["todo"].clone();
    assert_eq!((by_user["added_by"].clone(), by_user["size"].clone()), (json!({"kind": "user"}), Value::Null));
    let e = ok(post(s.port, &format!("/api/todos/{id}/edit"), &user, &json!({"title": "notes 2", "size": null})))["todo"].clone();
    assert_eq!((e["title"].clone(), e["text"].clone(), e["size"].clone()), (json!("notes 2"), json!("a link"), Value::Null));
    let r = ok(post(s.port, &format!("/api/todos/{id}/rank"), mc, &json!({"rank": -3})))["todo"].clone();
    assert_eq!(r["rank"], json!(-3));
    let a = ok(post(s.port, &format!("/api/todos/{id}/archive"), mc, &json!({})))["todo"].clone();
    assert_eq!(a["state"], json!("archived"));
    let list = ok(get(s.port, &format!("/api/projects/{p}/todos"), &user));
    assert_eq!((ids(list["items"].as_array().unwrap()), list["archived"].clone()), (vec![by_user["id"].as_str().unwrap().to_string()], json!(1)));
    assert_eq!(ids(ok(get(s.port, &format!("/api/projects/{p}/todos?state=archived"), mc))["items"].as_array().unwrap()), vec![id.clone()]);
    // Outside its state: an archived one is not edited, ranked, archived or started.
    for (route, body) in [("edit", json!({"text": "x"})), ("rank", json!({"rank": 1})), ("archive", json!({})), ("start", json!({}))] {
        let a = post(s.port, &format!("/api/todos/{id}/{route}"), &user, &body);
        assert_eq!((a.status, a.code().as_str()), (422, "projects.todo_state"), "{route}: {}", a.body);
    }
    let back = ok(post(s.port, &format!("/api/todos/{id}/restore"), &user, &json!({})))["todo"].clone();
    assert_eq!(back["state"], json!("open"));
    assert!(back["rank"].as_i64().unwrap() > by_user["rank"].as_i64().unwrap(), "restored at the end");
    let a = post(s.port, &format!("/api/todos/{id}/restore"), &user, &json!({}));
    assert_eq!((a.status, a.code().as_str()), (422, "projects.todo_state"), "an open one is not restored");
    // Every other principal is refused each route, with its row.
    let other = by_user["id"].as_str().unwrap();
    for (who, token) in [("the teamlead", fx.teamlead.as_str()), ("a worker", fx.worker.as_str()), ("a blind reviewer", fx.blind.as_str()), ("a worker of another intent", fx.other_worker.as_str())] {
        for (method, path, row, body) in [
            ("POST", format!("/api/projects/{p}/todos"), "W18", json!({"title": "x"})),
            ("POST", format!("/api/todos/{other}/edit"), "W18", json!({"text": "x"})),
            ("POST", format!("/api/todos/{other}/rank"), "W18", json!({"rank": 1})),
            ("POST", format!("/api/todos/{other}/archive"), "W18", json!({})),
            ("POST", format!("/api/todos/{id}/restore"), "W18", json!({})),
            ("POST", format!("/api/todos/{other}/start"), "W18a", json!({})),
            ("GET", format!("/api/projects/{p}/todos"), "R21", Value::Null),
            ("GET", format!("/api/projects/{p}/todos?state=archived"), "R21", Value::Null),
            ("GET", format!("/api/todos/{other}"), "R21", Value::Null),
        ] {
            let a = if method == "POST" { post(s.port, &path, token, &body) } else { get(s.port, &path, token) };
            assert_eq!(a.status, 403, "{who}: {method} {path}: {}", a.body);
            assert_eq!(a.json()["refused"]["params"]["row"], json!(row), "{who}: {method} {path}");
        }
    }
    // W18a: the to-do started, the draft it became, the card.
    let started = ok(post(s.port, &format!("/api/todos/{other}/start"), mc, &json!({})));
    assert_eq!((started["todo"]["state"].clone(), started["todo"]["intent"].clone()), (json!("started"), started["intent"]["id"].clone()));
    assert_eq!((started["intent"]["title"].clone(), started["intent"]["state"].clone(), started["intent"]["project"].clone()), (json!("second"), json!("draft"), json!(p)));
    assert!(started["card"].is_string());
    let a = post(s.port, &format!("/api/todos/{other}/start"), &user, &json!({}));
    assert_eq!((a.status, a.code().as_str()), (422, "projects.todo_state"), "a second start: {}", a.body);
    assert_eq!(ok(get(s.port, &format!("/api/todos/{other}"), &user))["todo"], started["todo"]);
    // A size that is none of S, M and L.
    let a = post(s.port, &format!("/api/projects/{p}/todos"), &user, &json!({"title": "y", "size": "XL"}));
    assert_eq!((a.status, a.code().as_str()), (422, "http.bad_size"));
    let a = get(s.port, &format!("/api/projects/{p}/todos?state=done"), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "http.bad_state"));
}

/// Decision 134: the start's record card is workriver's, in the project channel, to nobody:
/// no delivery is made of it. Its to-do is a part by R21's row (rule 1): present for the user
/// and the manager, absent for anyone R21 refuses who reads the message.
#[test]
fn the_card_has_no_recipient_and_no_delivery() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let t = ok(post(s.port, &format!("/api/projects/{p}/todos"), &user, &json!({"title": "share notes", "size": "S"})))["todo"]["id"].as_str().unwrap().to_string();
    let started = ok(post(s.port, &format!("/api/todos/{t}/start"), &user, &json!({})));
    let card = started["card"].as_str().unwrap().to_string();
    let no = started["intent"]["no"].clone();
    let mine = ok(get(s.port, &format!("/api/messages/{card}"), &user));
    let m = mine["message"].clone();
    assert_eq!((m["author"].clone(), m["kind"].clone(), m["recipient"].clone(), m["place"].clone()), (json!({"kind": "system"}), json!("system"), Value::Null, ok(get(s.port, &format!("/api/chat?place=project:{p}&limit=1"), &user))["messages"][0]["place"].clone()));
    assert_eq!((m["record"]["kind"].clone(), m["record"]["id"].clone()), (json!("todo"), json!(t)));
    let intent = started["intent"]["id"].as_str().unwrap();
    assert_eq!(m["text"], json!(format!("<@human> started the to-do as intent {intent}.")));
    assert_eq!(mine["records"]["todos"][&t], json!({"id": t, "intent": started["intent"]["id"]}), "what its card draws, not its text");
    let chat = ok(get(s.port, &format!("/api/chat?place=project:{p}&limit=200"), &user));
    assert!(ids(chat["messages"].as_array().unwrap()).contains(&card), "in the project channel");
    assert_eq!(chat["names"][intent]["name"], format!("i{no}"));
    assert_eq!(chat["names"][intent]["title"], "share notes");
    let deliveries: i64 = store(&fx).query_row("SELECT count(*) FROM delivery WHERE thing_id = ?1", [card.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(deliveries, 0, "no delivery of the card");
    let theirs = ok(get(s.port, &format!("/api/messages/{card}"), &fx.manager));
    let mut manager = theirs["message"].clone();
    let head = manager.as_object_mut().unwrap().remove("head").unwrap();
    assert_eq!(head, format!("[workriver] from workriver · message {card} · about todo {t} · reply: --project {p} --thread {card}"));
    assert_eq!((manager, &theirs["records"]), (m, &mine["records"]), "the manager reads the same, its to-do part included");
    for (who, token) in [("the teamlead", fx.teamlead.as_str()), ("a worker", fx.worker.as_str()), ("a blind reviewer", fx.blind.as_str()), ("a worker of another intent", fx.other_worker.as_str())] {
        let a = get(s.port, &format!("/api/messages/{card}"), token);
        match a.status {
            200 => {
                let got = a.json();
                assert_eq!(got["records"]["todos"], json!({}), "{who}: R21 refuses it the to-do");
                assert_eq!(got["message"]["record"]["kind"], json!("todo"), "{who}");
            }
            403 => {}
            other => panic!("{who}: {other} {}", a.body),
        }
    }
}

/// Decision 130: an intent's size, written by W8 and W9 and by a to-do's start, is in every
/// read of the intent (R1's sidebar, R4); absent where none was given. The page draws it
/// (`size_is_carried_and_shown` in the page's own tests).
#[test]
fn size_is_carried_and_shown() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let mc = fx.manager.as_str();
    let i = ok(post(s.port, &format!("/api/projects/{p}/intents"), mc, &json!({"title": "sized", "goal": "g", "size": "L"})))["intent"].clone();
    let id = i["id"].as_str().unwrap().to_string();
    assert_eq!(i["size"], json!("L"));
    let none = ok(post(s.port, &format!("/api/projects/{p}/intents"), mc, &json!({"title": "plain", "goal": "g"})))["intent"].clone();
    assert_eq!(none["size"], Value::Null);
    let side = |id: &str| whole(&s, &format!("/api/projects/{p}/sidebar"), &user).into_iter().find(|x| x["id"] == json!(id)).unwrap();
    assert_eq!(side(&id)["size"], json!("L"));
    assert_eq!(side(none["id"].as_str().unwrap())["size"], Value::Null);
    // W9: a size, kept when the edit names none, taken away by null.
    assert_eq!(ok(post(s.port, &format!("/api/intents/{id}/edit"), mc, &json!({"size": "S"})))["intent"]["size"], json!("S"));
    assert_eq!(ok(post(s.port, &format!("/api/intents/{id}/edit"), mc, &json!({"title": "sized 2"})))["intent"]["size"], json!("S"));
    assert_eq!(ok(get(s.port, &format!("/api/intents/{id}"), &user))["intent"]["size"], json!("S"));
    assert_eq!(ok(post(s.port, &format!("/api/intents/{id}/edit"), mc, &json!({"size": null})))["intent"]["size"], Value::Null);
    let a = post(s.port, &format!("/api/intents/{id}/edit"), mc, &json!({"size": "XS"}));
    assert_eq!((a.status, a.code().as_str()), (422, "http.bad_size"));
    let a = post(s.port, &format!("/api/projects/{p}/intents"), mc, &json!({"title": "t", "goal": "g", "size": "m"}));
    assert_eq!((a.status, a.code().as_str()), (422, "http.bad_size"));
    // A to-do's size goes to the draft it becomes.
    let t = ok(post(s.port, &format!("/api/projects/{p}/todos"), &user, &json!({"title": "from a to-do", "size": "M"})))["todo"]["id"].as_str().unwrap().to_string();
    let started = ok(post(s.port, &format!("/api/todos/{t}/start"), &user, &json!({})));
    assert_eq!(started["intent"]["size"], json!("M"));
    assert_eq!(side(started["intent"]["id"].as_str().unwrap())["size"], json!("M"));
}

/// W18 and W11 refuse a rank beyond the bound with its code; a to-do ranked at the bound
/// leaves the project's to-dos open to adding and restoring.
#[test]
fn a_rank_beyond_the_bound_is_refused_and_appending_still_works() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let most = workriver::projects::MOST_RANK;
    let list = format!("/api/projects/{p}/todos");
    let add = |title: &str| ok(post(s.port, &list, &user, &json!({"title": title})))["todo"]["id"].as_str().unwrap().to_string();
    let (a, b) = (add("upper"), add("restorable"));
    for rank in [most + 1, i64::MAX, i64::MIN] {
        let r = post(s.port, &format!("/api/todos/{a}/rank"), &user, &json!({"rank": rank}));
        assert_eq!((r.status, r.code().as_str()), (422, "rank.out_of_range"), "{rank}: {}", r.body);
    }
    ok(post(s.port, &format!("/api/todos/{a}/rank"), &user, &json!({"rank": most})));
    ok(post(s.port, &format!("/api/todos/{b}/archive"), &user, &json!({})));
    add("normal");
    assert_eq!(ok(post(s.port, &format!("/api/todos/{b}/restore"), &user, &json!({})))["todo"]["rank"], json!(most + 2));
    let i = ok(post(s.port, &format!("/api/projects/{p}/intents"), fx.manager.as_str(), &json!({"title": "ranked", "goal": "g"})))["intent"]["id"].as_str().unwrap().to_string();
    let r = post(s.port, &format!("/api/intents/{i}/rank"), &user, &json!({"rank": i64::MAX}));
    assert_eq!((r.status, r.code().as_str()), (422, "rank.out_of_range"), "{}", r.body);
    ok(post(s.port, &format!("/api/intents/{i}/rank"), &user, &json!({"rank": most})));
}

// --- A5a: a line's diff (R17) ---

/// `git <args>` in `dir` as a made-up author, with no configuration of the account's: its
/// output, trimmed.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "someone")
        .env("GIT_AUTHOR_EMAIL", "someone@example.org")
        .env("GIT_COMMITTER_NAME", "someone")
        .env("GIT_COMMITTER_EMAIL", "someone@example.org")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `text` written to `name` in `dir` and committed with `message`: the commit's hash.
fn commit(dir: &Path, name: &str, text: &str, message: &str) -> String {
    std::fs::write(dir.join(name), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// The first team's line's repository (`app`, a remote one) at its place in the served data
/// directory: `main` with a.txt; the line's branch `feat/x` made from it, with two commits
/// (a.txt changed, b.txt added); then `main` moved on (c.txt), which is not the line's. The
/// line's code is [`copied`]; a test that commits more copies it again.
struct Repo {
    dir: PathBuf,
    fork: String,
    c1: String,
    c2: String,
    on_main: String,
}

fn repo(fx: &Fx) -> Repo {
    let r = repo_not_copied(fx);
    copied(fx, &r.dir);
    r
}

/// [`repo`], for the line's machine to copy.
fn repo_not_copied(fx: &Fx) -> Repo {
    let dir = projects::project_dir(&fx.data, &fx.w.project).join("app");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    let fork = commit(&dir, "a.txt", "1\n", "the base");
    git(&dir, &["switch", "-q", "-c", "feat/x"]);
    let c1 = commit(&dir, "a.txt", "1\n2\n", "c1: a second line\n\nTask: u1#3");
    let c2 = commit(&dir, "b.txt", "b\n", "c2: b");
    git(&dir, &["switch", "-q", "main"]);
    let on_main = commit(&dir, "c.txt", "c\n", "main moves on");
    Repo { dir, fork, c1, c2, on_main }
}

/// Where the copies of the code are, unless the user names another place.
fn copies(fx: &Fx) -> PathBuf {
    fx.data.join("mirror")
}

/// What the line's machine does at a look (machines.md 5.2), whole when this returns: the first
/// team's line, as it is now in the repository at `dir`, is in the data service's copy, which is
/// made when it is not there. The machine can be at it in the same moment and pushes the same.
fn copied(fx: &Fx, dir: &Path) {
    copied_of(fx, &copies(fx), dir, &fx.line);
}

/// [`copied`] of any line on `feat/x` from `main`, into the copy under `root`: its pair's id.
fn copied_of(fx: &Fx, root: &Path, dir: &Path, line: &LineId) -> String {
    use std::os::unix::fs::DirBuilderExt;
    use workriver_scan::mirror::{self, Definition, Holds, Seen};
    let pushes = fx._dir.path().join("pushes");
    for made in [root, &pushes] {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(made).unwrap();
    }
    let id = fx.w.remote.as_str();
    let copy = root.join(format!("{id}.git"));
    let own = pushes.join(dir.file_name().unwrap());
    let of = [Definition { branch: "feat/x".into(), base: "main".into() }];
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let look = mirror::look(dir, &of).unwrap();
        let [Seen::Pair(pair)] = &look.lines[..] else { panic!("{look:?}") };
        let made = mirror::make(root, id, look.format);
        let held = mirror::pair(&copy, line.as_str());
        let expected = match held {
            Ok(Holds::Pair(held)) if !pair.replaces(Some(&held.pair), None) => return held.id,
            Ok(Holds::Pair(ref held)) => Some(held.id.as_str()),
            _ => None,
        };
        let end = mirror::push(&own, dir, &copy, line.as_str(), pair, expected, mirror::PUSH_LIMIT);
        assert!(Instant::now() < until, "made {made:?}, held {held:?}, pushed {end:?}");
    }
}

fn paths(files: &Value) -> Vec<String> {
    files["items"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().to_string()).collect()
}

/// A file's patch as the route gives it.
fn patch(f: &Value) -> &str {
    f["patch"].as_str().unwrap_or_else(|| panic!("no patch: {f}"))
}

fn hashes(d: &Value) -> Vec<String> {
    d["commits"].as_array().unwrap().iter().map(|c| c["hash"].as_str().unwrap().to_string()).collect()
}

/// R17: the line's change against its base (`base...head`: what `main` did since is not
/// in it), with each file's texts, and the line's commits newest first; the same for the
/// user, the teamlead and a worker of the intent.
#[test]
fn a_lines_diff_is_base_to_head_in_its_repository() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    for token in [&user, &fx.teamlead, &fx.worker] {
        let d = ok(get(s.port, &path, token));
        assert_eq!((d["line"].clone(), d["from"].clone(), d["to"].clone()), (json!(fx.line.as_str()), json!(r.fork), json!(r.c2)), "{d}");
        assert_eq!(d.get("commit"), None, "the whole line");
        assert_eq!(paths(&d["files"]), vec!["a.txt", "b.txt"], "{d}");
        assert_eq!(d["files"].get("next"), None, "one page");
        let a = &d["files"]["items"][0];
        assert_eq!((a["status"].clone(), a["add"].clone(), a["del"].clone(), a["omitted"].clone()), (json!("M"), json!(1), json!(0), json!(false)));
        assert!(patch(a).starts_with("diff --git a/a.txt b/a.txt\n") && patch(a).ends_with("@@ -1 +1,2 @@\n 1\n+2\n"), "git's own patch: {a}");
        assert_eq!((a.get("before"), a.get("after")), (None, None), "no texts");
        let b = &d["files"]["items"][1];
        assert_eq!(b["status"], json!("A"));
        assert!(patch(b).contains("\nnew file mode 100644\n") && patch(b).ends_with("@@ -0,0 +1 @@\n+b\n"), "{b}");
        assert_eq!(hashes(&d), vec![r.c2.clone(), r.c1.clone()], "newest first");
        assert_eq!(d["paths"], json!([{"path": "a.txt", "status": "M"}, {"path": "b.txt", "status": "A"}]), "every changed file by its path and state");
        assert_eq!(d["commits"][1]["subject"], json!("c1: a second line"));
        assert_eq!(d["commits"][1]["task"], json!("u1#3"));
    }
    assert!(!hashes(&ok(get(s.port, &path, &user))).contains(&r.on_main));
}

/// `?commit=`: one commit of the line, against its parent, with the line's commits beside it;
/// a commit that is not the line's is not here.
#[test]
fn one_commits_diff() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    let d = ok(get(s.port, &format!("{path}?commit={}", r.c1), &user));
    assert_eq!(d["commit"], json!(r.c1));
    assert_eq!(paths(&d["files"]), vec!["a.txt"]);
    assert!(patch(&d["files"]["items"][0]).ends_with("@@ -1 +1,2 @@\n 1\n+2\n"), "{d}");
    assert_eq!(hashes(&d), vec![r.c2.clone(), r.c1.clone()]);
    assert_eq!(d["paths"], json!([{"path": "a.txt", "status": "M"}]), "the commit's own files");
    for other in [r.on_main.as_str(), r.fork.as_str(), "0123456789012345678901234567890123456789"] {
        let a = get(s.port, &format!("{path}?commit={other}"), &user);
        assert_eq!((a.status, a.code().as_str()), (404, "diff.not_in_line"), "{other}: {}", a.body);
    }
    // A commit is named by its full id: anything else, an empty one too, is no parameter.
    for bad in ["", "main", "--all", &r.c1[..9], &"A".repeat(40), &"a".repeat(41)] {
        let a = get(s.port, &format!("{path}?commit={bad}"), &user);
        assert_eq!((a.status, a.code().as_str()), (422, "http.bad_commit"), "{bad:?}: {}", a.body);
    }
}

/// `?patches=no`: the line's commits with what each changed, and no patch; a merge by how much it
/// brought in, its paths left out. It is of the whole line, in one answer.
#[test]
fn the_commits_of_a_line_say_what_each_changed() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    git(&r.dir, &["merge", "-q", "--no-ff", "-m", "main again", "main"]);
    let merge = git(&r.dir, &["rev-parse", "HEAD"]);
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let path = format!("/api/lines/{}/diff?patches=no", fx.line.as_str());
    let held = ok(get(s.port, &format!("/api/lines/{}/code", fx.line.as_str()), &user))["copy"]["pair"].clone();
    for token in [&user, &fx.teamlead, &fx.worker] {
        let d = ok(get(s.port, &path, token));
        assert!(held.is_string() && d["pair"] == held, "which code it is of: {held}, {}", d["pair"]);
        assert_eq!((&d["files"]["items"], d.get("paths"), d.get("reading").is_some(), &d["more_commits"]), (&json!([]), None, true, &json!(false)), "{d}");
        assert_eq!(hashes(&d), [merge.as_str(), &r.c2, &r.c1]);
        let did: Vec<_> = d["commits"].as_array().unwrap().iter().map(|c| c["changed"].clone()).collect();
        assert_eq!(did, [
            json!({"merge": true, "files": 1, "add": 1, "del": 0, "paths": []}),
            json!({"merge": false, "files": 1, "add": 1, "del": 0, "paths": ["b.txt"]}),
            json!({"merge": false, "files": 1, "add": 1, "del": 0, "paths": ["a.txt"]})]);
        assert_eq!((&d["commits"][2]["task"], &d["commits"][1]["task"]), (&json!("u1#3"), &json!(null)));
    }
    assert_eq!(ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user))["commits"][0].get("changed"), None, "the diff itself does not count them");
    for token in [&fx.manager, &fx.blind, &fx.other_teamlead] {
        assert_eq!(get(s.port, &path, token).status, 403);
    }
    for bad in [path.replace("=no", "=yes"), format!("{path}&commit={}", r.c1), format!("{path}&limit=1")] {
        let a = get(s.port, &bad, &user);
        assert_eq!((a.status, a.code().as_str()), (422, "http.bad_patches"), "{bad}: {}", a.body);
    }
}

/// A line that was merged keeps the commits its tasks made: they are read from the last pair the
/// copy got that had a change to show, and one of them is linked by hand as before.
#[test]
fn a_merged_line_keeps_its_commits() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["merge", "-q", "--no-ff", "-m", "the line is merged", "feat/x"]);
    copied(&fx, &r.dir);
    let d = ok(get(s.port, &format!("/api/lines/{}/diff?patches=no", fx.line.as_str()), &user));
    assert_eq!(hashes(&d), [r.c2.as_str(), &r.c1]);
    assert_eq!(d["commits"][0]["changed"]["paths"], json!(["b.txt"]));
    let linked = post(s.port, &format!("/api/tasks/{}/commits", fx.implement), &user, &json!({"commit": &r.c1[..9]}));
    assert_eq!(ok(linked), json!({"commit": r.c1, "checked": true}));
}

/// T21, W40: a commit is linked to a task of its line by its id or the beginning of it, the later
/// link in place of the one before, and taken back; the rows of the intent's tasks say so.
#[test]
fn a_commit_is_linked_to_a_task_of_its_line_by_hand() {
    let made = std::cell::RefCell::new(None);
    let (fx, s, user) = serve_fx(Fx::with(|w, team, (worker, _)| {
        let line = w.n.b.read(|v| workriver::work::lines(w.n.b, v, &w.user, &team.intent)).unwrap()[0].id.clone();
        w.work().reopen_line(&team.tl, &line).unwrap();
        let mine = w.task(team, Kind::Implement, Some(&line));
        let _ = w.work().assign(&team.tl, &mine, &worker.id).unwrap();
        *made.borrow_mut() = Some(mine);
    }));
    let r = repo(&fx);
    let mine = made.into_inner().unwrap();
    let rows = format!("/api/intents/{}/tasks", fx.team.intent.as_str());
    let linked = || {
        let of = |r: &Value| r.get("linked").map(|l| (r["id"].as_str().unwrap().to_owned(), l.clone()));
        ok(get(s.port, &rows, &user))["items"].as_array().unwrap().iter().filter_map(of).collect::<Vec<_>>()
    };
    let link = |token: &str, task: &TaskId, commit: &str| post(s.port, &format!("/api/tasks/{task}/commits"), token, &json!({"commit": commit}));
    let unlink = |token: &str, body: Value| post(s.port, "/api/commits/unlink", token, &body);

    // One that names another task in its message too, by the beginning of its id.
    assert_eq!(ok(link(&fx.worker, &mine, &r.c1[..9])), json!({"commit": r.c1, "checked": true}));
    assert_eq!(ok(link(&fx.teamlead, &mine, &r.c2)), json!({"commit": r.c2, "checked": true}));
    let mut both = [r.c1.clone(), r.c2.clone()];
    both.sort();
    assert_eq!(linked(), [(mine.to_string(), json!(both))]);
    assert_eq!(ok(link(&user, &fx.implement, &r.c2)), json!({"commit": r.c2, "checked": true}));
    assert_eq!(linked().len(), 2);

    for (token, task) in [(&fx.worker, &fx.implement), (&fx.manager, &mine), (&fx.blind, &mine), (&fx.other_teamlead, &mine)] {
        assert_eq!(link(token, task, &r.c1).status, 403);
    }
    // A name that git would follow is no id, and neither is a commit of another branch the line's.
    git(&r.dir, &["branch", "beef", &r.c1]);
    for bad in ["", " ", "HEAD", "feat/x", "--all", &r.c1[..3], &r.c1.to_uppercase()] {
        let a = link(&user, &mine, bad);
        assert_eq!((a.status, a.code().as_str()), (422, "commit.which"), "{bad:?}: {}", a.body);
    }
    for other in ["beef", &r.on_main[..9], &r.fork] {
        let a = link(&user, &mine, other);
        assert_eq!((a.status, a.code().as_str()), (404, "diff.not_in_line"), "{other}: {}", a.body);
    }
    let a = link(&user, &fx.gate, &r.c1);
    assert_eq!((a.status, a.code().as_str()), (422, "commit.of_gate"), "{}", a.body);

    assert_eq!(unlink(&fx.worker, json!({"commit": &r.c2[..9]})).status, 403, "another task's now");
    assert_eq!(ok(unlink(&fx.worker, json!({"commit": &r.c1[..9]}))), json!({"commit": r.c1}));
    assert_eq!(unlink(&user, json!({"commit": r.c2, "task": mine.as_str()})).status, 404, "linked to another since");
    assert_eq!(ok(unlink(&user, json!({"commit": r.c2, "task": fx.implement.as_str()}))), json!({"commit": r.c2}));
    assert_eq!(linked(), []);
}

/// R17: a manager never touches code; a blind reviewer and a worker of another intent are
/// refused too, by the row; a line that is not here is not here.
#[test]
fn a_manager_is_refused_code() {
    let (fx, s, user) = served();
    repo(&fx);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    assert_eq!(get(s.port, &path, &user).status, 200);
    for token in [&fx.manager, &fx.blind, &fx.other_worker] {
        let a = get(s.port, &path, token);
        assert_eq!(a.status, 403, "{}", a.body);
        assert_eq!(a.json()["refused"]["params"]["row"], json!("R17"), "{}", a.body);
    }
    let a = get(s.port, &format!("/api/lines/{}/diff", LineId::new().as_str()), &user);
    assert_eq!(a.status, 404, "{}", a.body);
}

/// Rule 4: a large diff is paged by file, in one snapshot: going on reads the commits the
/// first page was read at, however the branch moved since; a fresh read sees the move. A
/// position is of its line and of its commit.
#[test]
fn the_diff_pages_by_file_in_one_snapshot() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    let first = ok(get(s.port, &format!("{path}?limit=1"), &user));
    assert_eq!(paths(&first["files"]), vec!["a.txt"]);
    assert_eq!(first["paths"], json!([{"path": "a.txt", "status": "M"}, {"path": "b.txt", "status": "A"}]), "the first page lists every file, its texts by pages");
    let next = first["files"]["next"].as_str().unwrap().to_string();
    let newest = || ok(get(s.port, &format!("/api/lines/{}/code", fx.line.as_str()), &user))["copy"]["pair"].clone();
    assert_eq!(first["pair"], newest());
    git(&r.dir, &["switch", "-q", "feat/x"]);
    let c3 = commit(&r.dir, "b.txt", "b2\n", "c3: b again");
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let second = ok(get(s.port, &format!("{path}?limit=1&after={next}"), &user));
    assert_eq!((second["from"].clone(), second["to"].clone()), (json!(r.fork), json!(r.c2)), "the first page's snapshot");
    assert_eq!(paths(&second["files"]), vec!["b.txt"]);
    assert!(patch(&second["files"]["items"][0]).ends_with("@@ -0,0 +1 @@\n+b\n"), "the first page's b.txt: {second}");
    assert_eq!(second["files"].get("next"), None, "the end");
    for listed in ["pair", "commits", "more_commits", "paths", "more_paths"] {
        assert_eq!(second.get(listed), None, "a page after the first lists no {listed}: {second}");
    }
    let fresh = ok(get(s.port, &path, &user));
    assert_eq!((fresh["to"].clone(), hashes(&fresh).len()), (json!(c3), 3));
    assert!(fresh["pair"] == newest() && fresh["pair"] != first["pair"], "newer code has another name: {fresh}");
    let a = get(s.port, &format!("{path}?limit=1&after={next}&commit={}", r.c1), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "position.invalid"));
}

/// A file shown whole (page.md 5.2: "show" between hunks, "whole file"): its patch with
/// every line as context, read in the snapshot of the reading the first page named
/// (`reading`), so a branch that moved since changes nothing; of the one commit read too; a
/// path that is not one of the reading's changed files is not read; a position of another
/// reading is refused.
#[test]
fn a_file_is_read_whole_in_its_readings_snapshot() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    let diff = format!("/api/lines/{}/diff", fx.line.as_str());
    let whole = format!("/api/lines/{}/whole", fx.line.as_str());
    let first = ok(get(s.port, &diff, &user));
    let reading = first["reading"].as_str().unwrap().to_string();
    git(&r.dir, &["switch", "-q", "feat/x"]);
    commit(&r.dir, "a.txt", "1\n2\n3\n", "c3: a third line");
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let a = ok(get(s.port, &format!("{whole}?reading={reading}&path=a.txt"), &user));
    assert_eq!((a["from"].clone(), a["to"].clone()), (json!(r.fork), json!(r.c2)), "the reading's snapshot: {a}");
    assert_eq!((a["file"]["path"].clone(), a["file"]["status"].clone(), a["file"]["add"].clone(), a["file"]["del"].clone()), (json!("a.txt"), json!("M"), json!(1), json!(0)));
    assert!(patch(&a["file"]).ends_with("@@ -1 +1,2 @@\n 1\n+2\n"), "{a}");
    let one = ok(get(s.port, &format!("{diff}?commit={}", r.c1), &user));
    let of_one = one["reading"].as_str().unwrap();
    let a1 = ok(get(s.port, &format!("{whole}?commit={}&reading={of_one}&path=a.txt", r.c1), &user));
    assert_eq!(a1["commit"], json!(r.c1));
    let not = get(s.port, &format!("{whole}?reading={reading}&path=b.txt%20"), &user);
    assert_eq!((not.status, not.code().as_str()), (404, "diff.not_changed"), "{}", not.body);
    let other = get(s.port, &format!("{whole}?commit={}&reading={reading}&path=a.txt", r.c1), &user);
    assert_eq!((other.status, other.code().as_str()), (422, "position.invalid"));
    let none = get(s.port, &format!("{whole}?path=a.txt"), &user);
    assert_eq!((none.status, none.code().as_str()), (422, "http.no_reading"));
}

/// The route's whole-file answers the page's tests are fed (`whole.json` beside route.json):
/// a file changed at its start, its middle and its end (the page's gaps and "show"), one whose
/// gap is over 200 lines ("show 20"), one whose hunks are text but not every line (Latin-1 far
/// from its change: shown in hunks, never whole), a file over the size limit of a text. Written
/// again when `UPDATE_FIXTURES` is set.
#[test]
fn whole_files_through_the_route() {
    let (fx, s, user) = served();
    let dir = projects::project_dir(&fx.data, &fx.w.project).join("app");
    std::fs::create_dir_all(&dir).unwrap();
    let lines = |changed: &[usize]| (1..=60).map(|k| if changed.contains(&k) { format!("let v{k} = {k} // now\n") } else { format!("let v{k} = {k}\n") }).collect::<String>();
    git(&dir, &["init", "-q", "-b", "main"]);
    let wide = |changed: &[usize]| (1..=500).map(|k| if changed.contains(&k) { format!("{k} now\n") } else { format!("{k}\n") }).collect::<String>();
    let latin = |first: &str| [format!("{first}\n").into_bytes(), (2..=40).flat_map(|k| if k == 30 { b"caf\xe9\n".to_vec() } else { format!("{k}\n").into_bytes() }).collect()].concat();
    std::fs::write(dir.join("long.ts"), lines(&[])).unwrap();
    std::fs::write(dir.join("wide.txt"), wide(&[])).unwrap();
    std::fs::write(dir.join("latin.txt"), latin("1")).unwrap();
    std::fs::write(dir.join("big.txt"), vec![b'a'; 512 * 1024 + 1]).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "the base"]);
    git(&dir, &["switch", "-q", "-c", "feat/x"]);
    std::fs::write(dir.join("long.ts"), lines(&[2, 30, 59])).unwrap();
    std::fs::write(dir.join("wide.txt"), wide(&[2, 480])).unwrap();
    std::fs::write(dir.join("latin.txt"), latin("one")).unwrap();
    std::fs::write(dir.join("big.txt"), vec![b'b'; 512 * 1024 + 1]).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "three lines"]);
    git(&dir, &["switch", "-q", "main"]);
    copied(&fx, &dir);
    let first = ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user));
    let reading = first["reading"].as_str().unwrap();
    let read = |path: &str| ok(get(s.port, &format!("/api/lines/{}/whole?reading={reading}&path={path}", fx.line.as_str()), &user))["file"].clone();
    let long = read("long.ts");
    assert_eq!(patch(&long).matches("\n@@ ").count(), 1, "{long}");
    assert!(patch(&long).contains("\n@@ -1,60 +1,60 @@\n"), "{long}");
    let big = read("big.txt");
    assert_eq!((big["omitted"].clone(), big.get("patch")), (json!(true), None));
    let latin = read("latin.txt");
    assert_eq!((latin["omitted"].clone(), latin.get("patch")), (json!(true), None), "not every line is text: not whole");
    let in_hunks = first["files"]["items"].as_array().unwrap().iter().find(|f| f["path"] == "latin.txt").unwrap().clone();
    assert!(patch(&in_hunks).contains("+one\n"), "its hunk is text: {in_hunks}");
    let wide = read("wide.txt");
    let got = json!({"files": first["files"]["items"], "whole": {"long.ts": long, "wide.txt": wide, "latin.txt": latin, "big.txt": big}});
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/src/next/code/__fixtures__/whole.json");
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(&file, format!("{}\n", serde_json::to_string_pretty(&got).unwrap())).unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_default()).unwrap_or(Value::Null);
    assert_eq!(kept, got, "the page's fixture is not the route's answer: run this test with UPDATE_FIXTURES=1 and look at the change");
}

/// Where the page's tests read the route's answer for every kind of change: what this test
/// reads, as it is (lesson of the slices: a component is fed what the service writes).
fn route_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/src/next/code/__fixtures__/route.json")
}

/// Every kind of change a line's diff shows, in one commit of the line, read through the route
/// and kept as the page's fixture: a text changed, a mode changed alone, a binary file, a file
/// renamed with and without a change (no renames are found: each is a delete and an add), no
/// newline at the end, an empty file, a file over the size limit of a text, a file deleted, a
/// submodule's pointer, a name with a quote and another script, a text with a direction mark,
/// a file made a symlink, a symlink made a file and a file made a submodule (a type change:
/// two of git's sections for one entry).
/// The fixture is written again when `UPDATE_FIXTURES` is set; otherwise the answer must be it.
#[test]
fn every_kind_of_change_through_the_route() {
    let (fx, s, user) = served();
    let dir = projects::project_dir(&fx.data, &fx.w.project).join("app");
    std::fs::create_dir_all(&dir).unwrap();
    let put = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    for (name, bytes) in [("a.txt", &b"1\n2\n3\n"[..]), ("run.sh", b"echo\n"), ("bin.dat", b"a\0b"), ("old.txt", b"same\n"), ("was.txt", b"a\nb\n"), ("n.txt", b"x"), ("gone.txt", b"bye\n"), ("link.txt", b"was a file\n"), ("mod.txt", b"was a file\n")] {
        put(name, bytes);
    }
    std::os::unix::fs::symlink("a.txt", dir.join("file.txt")).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "the base"]);
    git(&dir, &["switch", "-q", "-c", "feat/x"]);
    put("a.txt", b"1\ntwo\n3\n4\n");
    std::fs::set_permissions(dir.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    put("bin.dat", b"a\0c");
    git(&dir, &["mv", "old.txt", "new.txt"]);
    git(&dir, &["mv", "was.txt", "now.txt"]);
    put("now.txt", b"a\nc\n");
    put("n.txt", b"y");
    put("empty.txt", b"");
    put("big.txt", &vec![b'a'; 512 * 1024 + 1]);
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    put("名 \"q\".txt", b"q\n");
    put("bidi.txt", "x\u{202E}y\n".as_bytes());
    std::fs::remove_file(dir.join("link.txt")).unwrap();
    std::os::unix::fs::symlink("a.txt", dir.join("link.txt")).unwrap();
    std::fs::remove_file(dir.join("file.txt")).unwrap();
    put("file.txt", b"now a file\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["update-index", "--add", "--cacheinfo", &format!("160000,{},sub", "1".repeat(40))]);
    std::fs::remove_file(dir.join("mod.txt")).unwrap();
    git(&dir, &["update-index", "--cacheinfo", &format!("160000,{},mod.txt", "2".repeat(40))]);
    git(&dir, &["commit", "-q", "-m", "every kind"]);
    git(&dir, &["switch", "-q", "main"]);
    copied(&fx, &dir);
    let d = ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user));
    let got = json!({"paths": d["paths"], "more_paths": d["more_paths"], "files": d["files"]});
    let items = got["files"]["items"].as_array().unwrap();
    let by = |p: &str| items.iter().find(|f| f["path"] == json!(p)).unwrap_or_else(|| panic!("{p}: {got}"));
    let shape = |p: &str| (by(p)["status"].as_str().unwrap().to_string(), by(p)["add"].as_u64().unwrap(), by(p)["del"].as_u64().unwrap(), by(p)["omitted"].as_bool().unwrap());
    assert_eq!(shape("a.txt"), ("M".into(), 2, 1, false));
    assert!(patch(by("run.sh")).contains("\nold mode 100644\nnew mode 100755\n"));
    assert!(patch(by("bin.dat")).contains("Binary files a/bin.dat and b/bin.dat differ"));
    assert_eq!((shape("old.txt").0, shape("new.txt").0, shape("was.txt").0, shape("now.txt").0), ("D".into(), "A".into(), "D".into(), "A".into()));
    assert!(patch(by("n.txt")).contains("\\ No newline at end of file"));
    assert_eq!(shape("empty.txt"), ("A".into(), 0, 0, false));
    assert_eq!(shape("big.txt"), ("A".into(), 0, 0, true));
    assert_eq!(by("big.txt").get("patch"), None);
    assert_eq!(shape("gone.txt"), ("D".into(), 0, 1, false));
    assert!(patch(by("sub")).contains(&format!("+Subproject commit {}", "1".repeat(40))));
    assert_eq!(shape("名 \"q\".txt"), ("A".into(), 1, 0, false));
    for (p, from, to) in [("link.txt", "100644", "120000"), ("file.txt", "120000", "100644"), ("mod.txt", "100644", "160000")] {
        assert_eq!(shape(p), ("T".into(), 1, 1, false), "{p}");
        let text = patch(by(p));
        assert_eq!(text.matches("diff --git ").count(), 2, "{text}");
        assert!(text.contains(&format!("deleted file mode {from}\n")) && text.contains(&format!("new file mode {to}\n")), "{text}");
    }
    assert_eq!(items.len(), got["paths"].as_array().unwrap().len(), "one page holds them all");
    let file = route_fixture();
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        // A direction mark is kept escaped, so the committed file shows no reordered text.
        let text: String = serde_json::to_string_pretty(&got).unwrap().chars().map(|c| if matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}') { format!("\\u{:04x}", c as u32) } else { c.to_string() }).collect();
        std::fs::write(&file, format!("{text}\n")).unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap_or_default()).unwrap_or(Value::Null);
    assert_eq!(kept, got, "the page's fixture is not the route's answer: run this test with UPDATE_FIXTURES=1 and look at the change");
}

/// `n` files of `size` bytes each, named `name-<k>.txt`, committed at once on the branch
/// checked out in `dir`.
fn many(dir: &Path, name: &str, n: usize, size: usize, message: &str) {
    for k in 0..n {
        std::fs::write(dir.join(format!("{name}-{k:02}.txt")), "x\n".repeat(size / 2)).unwrap();
    }
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// One request reads a bounded amount: a page holds at most 4 MiB of text (one file at
/// least), a file over the size limit of a text keeps its path and state with its text
/// omitted, a text that is not UTF-8 is not shown as text (what is counted is what is
/// returned), and the commits listed are the newest 200, saying that more are there, while
/// any of the line's commits can still be read.
#[test]
fn one_request_reads_a_bounded_amount() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    std::fs::write(r.dir.join("big.txt"), "y\n".repeat(300 * 1024)).unwrap();
    std::fs::write(r.dir.join("latin1.txt"), vec![0xe9; 400 * 1024]).unwrap();
    many(&r.dir, "half", 10, 500 * 1024, "ten files of 500 KiB");
    for k in 0..200 {
        git(&r.dir, &["commit", "-q", "--allow-empty", "-m", &format!("empty {k}")]);
    }
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    let first = ok(get(s.port, &path, &user));
    let n = first["files"]["items"].as_array().unwrap().len();
    assert!(n < 14 && first["files"]["next"].is_string(), "{n} files on the first page");
    let mut texts = 0;
    let mut files = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let url = match &after {
            Some(a) => format!("{path}?after={a}"),
            None => path.clone(),
        };
        let page = ok(get(s.port, &url, &user));
        let items = page["files"]["items"].as_array().unwrap();
        // A patch's text: its hunks' lines, each less its mark.
        let hunks = |p: &str| p.split_inclusive('\n').skip_while(|l| !l.starts_with("@@")).filter(|l| !l.starts_with("@@") && !l.starts_with('\\')).map(|l| l.len() - 1).sum::<usize>();
        let lines = |p: &str| p.matches('\n').count();
        let patched: Vec<&str> = items.iter().filter_map(|f| f["patch"].as_str()).collect();
        let bytes: usize = patched.iter().map(|p| hunks(p)).sum();
        assert!(bytes <= 4 << 20 || items.len() == 1, "{bytes} bytes of text on one page");
        let sent: usize = patched.iter().map(|p| p.len()).sum();
        assert!(sent <= bytes + patched.iter().map(|p| lines(p)).sum::<usize>() + 1024 * items.len(), "{sent} bytes of patch for {bytes} of text");
        texts += bytes;
        files.extend(items.iter().cloned());
        match page["files"].get("next") {
            Some(Value::String(n)) => after = Some(n.clone()),
            _ => break,
        }
    }
    assert_eq!(files.len(), 14, "a.txt, b.txt, big.txt, latin1.txt and the ten");
    // The ten, and a.txt's "1" kept and "2" added, b.txt's "b" added: each line once.
    assert_eq!(texts, 10 * 500 * 1024 + "1\n2\n".len() + "b\n".len());
    let big = files.iter().find(|f| f["path"] == json!("big.txt")).unwrap();
    assert_eq!((big["status"].clone(), big["omitted"].clone(), big.get("patch")), (json!("A"), json!(true), None), "{big}");
    let latin1 = files.iter().find(|f| f["path"] == json!("latin1.txt")).unwrap();
    assert_eq!((latin1["status"].clone(), latin1["omitted"].clone(), latin1.get("patch")), (json!("A"), json!(true), None), "{latin1}");
    assert_eq!(first["commits"].as_array().unwrap().len(), 200);
    assert_eq!(first["more_commits"], json!(true));
    let old = ok(get(s.port, &format!("{path}?commit={}", r.c1), &user));
    assert_eq!((old["commit"].clone(), paths(&old["files"])), (json!(r.c1), vec!["a.txt".to_string()]), "an older commit than those listed is the line's still");
}

/// The first page lists the changed files up to what the tree draws: 1,000 rows, a file and
/// each folder it opens counted; those left out are counted ("N more files not listed"), and
/// the files themselves still page to the end.
#[test]
fn the_first_page_lists_paths_up_to_a_thousand_rows_of_the_tree() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    let blob = git(&r.dir, &["hash-object", "-w", "--stdin"]);
    // a.txt and b.txt (2 rows), 995 files (997), d/e/f.txt (its two folders and itself: 1,000),
    // then z.txt, which would be the 1,001st.
    let mut index: String = (0..995).map(|k| format!("100644 {blob}\tc{k:04}.txt\n")).collect();
    index += &format!("100644 {blob}\td/e/f.txt\n100644 {blob}\tz.txt\n");
    let mut put = Command::new("git").arg("-C").arg(&r.dir).args(["update-index", "--index-info"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut put.stdin.take().unwrap(), index.as_bytes()).unwrap();
    assert!(put.wait().unwrap().success());
    git(&r.dir, &["commit", "-q", "-m", "many"]);
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let first = ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user));
    let listed = first["paths"].as_array().unwrap();
    assert_eq!((listed.len(), listed.last().unwrap()["path"].clone(), first["more_paths"].clone()), (998, json!("d/e/f.txt"), json!(1)), "z.txt is the one left out");
}

/// What is left of the review's argument bound: a file replaced by a folder of so many files
/// of long names right under it that even one exclusion each is over workriver's own bound on
/// a git call's paths (1,000 of 250 bytes: about 270 KB, under every system's bound for a
/// process's arguments, so the same here as on any platform). git does not run; the page is the
/// read's ordinary refusal, never a part of the patch.
#[test]
fn a_file_replaced_by_more_files_than_git_can_be_told_of_is_the_reads_refusal() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    let blob = git(&r.dir, &["hash-object", "-w", "--stdin"]);
    let put = |index: &str| {
        let mut put = Command::new("git").arg("-C").arg(&r.dir).args(["update-index", "--index-info"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut put.stdin.take().unwrap(), index.as_bytes()).unwrap();
        assert!(put.wait().unwrap().success());
    };
    put(&format!("100644 {blob}\tdir\n"));
    git(&r.dir, &["commit", "-q", "-m", "a file"]);
    let long = "n".repeat(245);
    let mut index = format!("0 {}\tdir\n", "0".repeat(40));
    index += &(0..1_000).map(|k| format!("100644 {blob}\tdir/{long}{k:05}\n")).collect::<String>();
    put(&index);
    git(&r.dir, &["commit", "-q", "-m", "a folder of its name"]);
    let hash = git(&r.dir, &["rev-parse", "HEAD"]);
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let a = get(s.port, &format!("/api/lines/{}/diff?commit={hash}", fx.line.as_str()), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "diff.unreadable"), "{}", a.body);
    assert!(!a.body.contains("diff --git"), "{}", a.body);
}

/// A file read whole is found among the files named as they are: a name that is not UTF-8 reads,
/// its bytes replaced, as another file's real name, and is listed first; the real file is still
/// the one read.
#[test]
fn a_file_read_whole_is_the_one_its_name_is_not_one_that_reads_alike() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    let blob = git(&r.dir, &["hash-object", "-w", "--stdin"]);
    // 0x80 alone is not UTF-8: read as "a\u{FFFD}.txt", and listed before the real one (0x80 < 0xEF).
    let out = Command::new("git").arg("-C").arg(&r.dir).args(["update-index", "--add", "--cacheinfo"]).arg(std::ffi::OsStr::from_bytes(&[format!("100644,{blob},").as_bytes(), b"a\x80.txt"].concat())).status().unwrap();
    assert!(out.success());
    std::fs::write(r.dir.join("a\u{FFFD}.txt"), "real\n").unwrap();
    git(&r.dir, &["add", "--", "a\u{FFFD}.txt"]);
    git(&r.dir, &["commit", "-q", "-m", "a file whose name reads like the other"]);
    git(&r.dir, &["switch", "-q", "main"]);
    copied(&fx, &r.dir);
    let first = ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user));
    let named: Vec<&str> = first["paths"].as_array().unwrap().iter().map(|p| p["path"].as_str().unwrap()).collect();
    assert_eq!(named.iter().filter(|p| **p == "a\u{FFFD}.txt").count(), 2, "{named:?}");
    let reading = first["reading"].as_str().unwrap();
    let f = ok(get(s.port, &format!("/api/lines/{}/whole?reading={reading}&path=a%EF%BF%BD.txt", fx.line.as_str()), &user))["file"].clone();
    assert_eq!((f["omitted"].clone(), f["status"].clone()), (json!(false), json!("A")), "{f}");
    assert!(patch(&f).ends_with("@@ -0,0 +1 @@\n+real\n"), "{f}");
}

/// Rule 4 with git's own paths: a position names the place in the diff's list, not a path, so
/// a path too long for a position and two paths that read alike once made text both page to
/// the end, each file once.
#[test]
fn any_path_pages_to_the_end() {
    let (fx, s, user) = served();
    let r = repo(&fx);
    git(&r.dir, &["switch", "-q", "feat/x"]);
    let blob = git(&r.dir, &["hash-object", "-w", "--stdin"]);
    let deep = format!("{}/z.txt", vec!["d".repeat(200); 15].join("/"));
    git(&r.dir, &["update-index", "--add", "--cacheinfo", &format!("100644,{blob},{deep}")]);
    for bytes in [&b"same\xff.txt"[..], &b"same\xfe.txt"[..]] {
        let out = Command::new("git").arg("-C").arg(&r.dir).args(["update-index", "--add", "--cacheinfo"]).arg(std::ffi::OsStr::from_bytes(&[format!("100644,{blob},").as_bytes(), bytes].concat())).status().unwrap();
        assert!(out.success());
    }
    // Made in the index only: no file system takes the deep path, and main has none of them.
    git(&r.dir, &["commit", "-q", "-m", "paths"]);
    git(&r.dir, &["switch", "-q", "-f", "main"]);
    copied(&fx, &r.dir);
    let path = format!("/api/lines/{}/diff", fx.line.as_str());
    let mut seen = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..20 {
        let url = match &after {
            Some(a) => format!("{path}?limit=1&after={a}"),
            None => format!("{path}?limit=1"),
        };
        let page = ok(get(s.port, &url, &user));
        seen.extend(paths(&page["files"]));
        match page["files"].get("next") {
            Some(Value::String(n)) => after = Some(n.clone()),
            _ => break,
        }
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert!(seen.contains(&deep));
}

/// A copy's place is read and nothing above it: a folder that is no copy, inside one that is a
/// repository with the line's branch, is not that repository.
#[test]
fn nothing_above_the_place_is_read() {
    let (fx, s, user) = served();
    let above = copies(&fx);
    std::fs::create_dir_all(above.join(format!("{}.git", fx.w.remote.as_str()))).unwrap();
    std::fs::set_permissions(&above, std::fs::Permissions::from_mode(0o700)).unwrap();
    git(&above, &["init", "-q", "-b", "main"]);
    commit(&above, "secret.txt", "not the line's\n", "another repository");
    git(&above, &["switch", "-q", "-c", "feat/x"]);
    commit(&above, "secret.txt", "still not\n", "on its feat/x");
    let a = get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "diff.unreadable"), "{}", a.body);
}

/// Positions belong to one process. Get them with the real git, then put an older one
/// first on this daemon's PATH so the reads from a position reach git too.
#[test]
fn every_code_read_names_the_old_git_and_the_version_needed() {
    check_old_git("2.43.0", "unknown");
    check_old_git("2.16.0", "Unknown");
}

fn check_old_git(version: &str, unknown: &str) {
    let fx = Fx::new();
    let r = repo(&fx);
    let home = TempDir::new().unwrap();
    let path = format!("{}:{}", home.path().display(), std::env::var("PATH").unwrap());
    let s = Serve::with(&fx.data, &[("HOME", home.path().to_str().unwrap()), ("PATH", &path), ("LC_ALL", "zh_CN.UTF-8")]).unwrap();
    let user = session(&s);
    let line = format!("/api/lines/{}", fx.line.as_str());
    let first = ok(get(s.port, &format!("{line}/diff?limit=1"), &user));
    let next = first["files"]["next"].as_str().unwrap();
    let reading = first["reading"].as_str().unwrap();
    let commit = format!("commit={}", r.c1);
    let one = ok(get(s.port, &format!("{line}/diff?{commit}"), &user));
    let of_one = one["reading"].as_str().unwrap();

    let git = home.path().join("git");
    std::fs::write(&git, format!(r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'git version {version}'; exit 0; fi
for arg do
    if [ "$arg" = --no-lazy-fetch ]; then
        if [ "$LC_ALL" = C ]; then echo '{unknown} option: --no-lazy-fetch' >&2; else echo '未知选项：--no-lazy-fetch' >&2; fi
        exit 129
    fi
done
: > "$HOME/unprotected"
exit 1
"#)).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let reads = [
        "diff".to_string(),
        format!("diff?{commit}"),
        format!("diff?after={next}"),
        format!("whole?reading={reading}&path=a.txt"),
        format!("whole?{commit}&reading={of_one}&path=a.txt"),
    ];
    let answers = reads.map(|read| get(s.port, &format!("{line}/{read}"), &user));
    assert!(!home.path().join("unprotected").exists());
    assert_eq!(answers.each_ref().map(|a| a.code()), ["diff.git_too_old"; 5], "Git {version}");
    for a in answers {
        assert_eq!(a.status, 422, "{}", a.body);
        let why = &a.json()["refused"];
        assert_eq!(why["params"], json!({"machine": "here", "found": version, "required": "2.45"}));
        let message = why["message"].as_str().unwrap();
        assert!(message.contains(version) && message.contains("2.45"), "{message}");
    }

    // A shell's word for a program that is not there.
    std::fs::write(&git, "#!/bin/sh\nexit 127\n").unwrap();
    let a = get(s.port, &format!("{line}/diff"), &user);
    assert_eq!((a.status, a.code().as_str()), (422, "diff.no_git"), "{}", a.body);
    assert_eq!(a.json()["refused"]["params"], json!({"machine": "here", "required": "2.45"}));
}

/// "Base" is the base or its upstream, whichever the branch forked from: a local base behind
/// its upstream, with the line's branch made from the newer upstream, gives the line only its
/// own commits; what the upstream has beyond the local base is the base's.
#[test]
fn a_stale_local_base_is_measured_from_its_upstream() {
    let (fx, s, user) = served();
    let dir = projects::project_dir(&fx.data, &fx.w.project).join("app");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    commit(&dir, "a.txt", "1\n", "the base");
    git(&dir, &["remote", "add", "origin", "https://example.invalid/app.git"]);
    let upstream = commit(&dir, "u.txt", "upstream\n", "on the upstream only");
    git(&dir, &["update-ref", "refs/remotes/origin/main", &upstream]);
    git(&dir, &["reset", "-q", "--hard", "HEAD~1"]);
    git(&dir, &["branch", "-q", "--set-upstream-to=origin/main", "main"]);
    git(&dir, &["switch", "-q", "-c", "feat/x", "origin/main"]);
    let mine = commit(&dir, "m.txt", "mine\n", "the line's own");
    git(&dir, &["switch", "-q", "main"]);
    copied(&fx, &dir);
    let d = ok(get(s.port, &format!("/api/lines/{}/diff", fx.line.as_str()), &user));
    assert_eq!(d["from"], json!(upstream));
    assert_eq!(hashes(&d), vec![mine]);
    assert_eq!(paths(&d["files"]), vec!["m.txt"]);
}

// --- A8: the agents' routes, T1 to T17 with T6a ---

/// Every caller of [`Fx`] with a token, by name.
fn everyone<'a>(fx: &'a Fx, user: &'a str) -> Vec<(&'static str, &'a str)> {
    vec![
        ("the user", user),
        ("the manager", &fx.manager),
        ("the teamlead", &fx.teamlead),
        ("the worker", &fx.worker),
        ("the blind reviewer", &fx.blind),
        ("the other intent's worker", &fx.other_worker),
        ("the other intent's teamlead", &fx.other_teamlead),
    ]
}

/// `path` with `body` is refused for every caller but those named in `allowed`, with 403 and
/// the row `row`.
fn refused_but(fx: &Fx, s: &Serve, user: &str, path: &str, body: &Value, allowed: &[&str], row: &str) {
    for (who, token) in everyone(fx, user) {
        if allowed.contains(&who) {
            continue;
        }
        let a = post(s.port, path, token, body);
        assert_eq!(a.status, 403, "{row} {path}: {who} was not refused: {}", a.body);
        let r = &a.json()["refused"];
        assert_eq!((r["kind"].clone(), r["params"]["row"].clone()), (json!("not_allowed"), json!(row)), "{path}: {who}: {r}");
    }
}

/// A refusal in the wrong state: 422, and its message says why.
fn refused_in_state(a: Answer, why: &str) {
    assert_eq!(a.status, 422, "{}", a.body);
    let r = &a.json()["refused"];
    assert_eq!(r["kind"], json!("invalid"), "{r}");
    assert!(r["message"].as_str().unwrap().contains(why), "{why:?} in {r}");
}

/// The agent `id` as the user reads it.
fn agent_row(s: &Serve, user: &str, id: &str) -> Value {
    ok(get(s.port, &format!("/api/agents/{id}"), user))["agent"].clone()
}

/// The task `id` as the user reads it.
fn task_row(s: &Serve, user: &str, id: &str) -> Value {
    ok(get(s.port, &format!("/api/tasks/{id}"), user))["task"].clone()
}

#[test]
fn t2_to_t7_a_teamleads_lines_and_tasks_through_http() {
    let (fx, s, user) = served();
    let tl = &fx.teamlead;
    let i = fx.team.intent.as_str();
    let lead = ["the teamlead"];
    // T2 line add, line edit.
    let path = format!("/api/intents/{i}/lines");
    let new = |title: &str| json!({"title": title, "repository": fx.w.remote, "branch": format!("feat/{title}"), "base": "main"});
    refused_but(&fx, &s, &user, &path, &new("l2"), &lead, "T2");
    let l = ok(post(s.port, &path, tl, &new("l2")));
    let l2 = l["line"]["id"].as_str().unwrap().to_string();
    assert_eq!((l["line"]["title"].clone(), l["line"]["state"].clone(), l["line"]["intent"].clone()), (json!("l2"), json!("open"), json!(i)));
    let path = format!("/api/lines/{l2}/edit");
    refused_but(&fx, &s, &user, &path, &json!({"title": "l2b"}), &lead, "T2");
    assert_eq!(ok(post(s.port, &path, tl, &json!({"title": "l2b"})))["line"]["title"], json!("l2b"));
    refused_in_state(post(s.port, &path, tl, &json!({"base": " "})), "the base is empty");
    // T3 line close, line drop.
    let path = format!("/api/lines/{l2}/close");
    refused_but(&fx, &s, &user, &path, &json!({"handoff": "h"}), &lead, "T3");
    let c = ok(post(s.port, &path, tl, &json!({"handoff": "h"})));
    assert_eq!((c["line"]["state"].clone(), c["handoff"].is_string()), (json!("closed"), true), "{c}");
    refused_in_state(post(s.port, &path, tl, &json!({"handoff": "h"})), "not open");
    let l3 = ok(post(s.port, &format!("/api/intents/{i}/lines"), tl, &new("l3")))["line"]["id"].as_str().unwrap().to_string();
    let path = format!("/api/lines/{l3}/drop");
    let why = json!({"reason": "not needed"});
    refused_but(&fx, &s, &user, &path, &why, &["the teamlead", "the user", "the other intent's teamlead"], "W41,T3");
    assert_eq!(post(s.port, &path, &fx.other_teamlead, &why).status, 403);
    // Who acts is the session's: a request that names someone is no request.
    assert_eq!(post(s.port, &path, &user, &json!({"reason": "x", "by": "user"})).code(), "http.bad_body");
    refused_in_state(post(s.port, &path, tl, &json!({})), "ending a line needs a reason: `workriver line drop LINE --text WHY`");
    let d = ok(post(s.port, &path, tl, &why))["line"].clone();
    assert_eq!((d["state"].clone(), d["ended"]["by"].clone(), d["ended"]["why"].clone(), d["ended"]["at"].is_string()), (json!("dropped"), json!(fx.team.lead.id.as_str()), json!("not needed"), true), "{d}");
    refused_in_state(post(s.port, &path, tl, &why), "not open");
    // W41: the user's, by the same route; where a line stands is said in its intent's list alone.
    let mut l4 = new("l4");
    l4["purpose"] = json!("what for");
    let l4 = ok(post(s.port, &format!("/api/intents/{i}/lines"), tl, &l4))["line"].clone();
    assert_eq!((l4["purpose"].clone(), l4["standing"].clone()), (json!("what for"), Value::Null));
    let of = |id: &Value| ok(get(s.port, &format!("/api/intents/{i}"), &user))["lines"].as_array().unwrap().iter().find(|l| l["id"] == *id).unwrap().clone();
    assert_eq!((of(&l4["id"])["standing"].clone(), of(&json!(l2))["standing"].clone()), (json!("working"), Value::Null));
    let d = ok(post(s.port, &format!("/api/lines/{}/drop", l4["id"].as_str().unwrap()), &user, &why))["line"].clone();
    assert_eq!((d["ended"]["by"].clone(), of(&l4["id"])["standing"].clone()), (json!("user"), Value::Null));
    // T4 line reopen.
    let path = format!("/api/lines/{l2}/reopen");
    refused_but(&fx, &s, &user, &path, &json!({}), &lead, "T4");
    assert_eq!(ok(post(s.port, &path, tl, &json!({})))["line"]["state"], json!("open"));
    refused_in_state(post(s.port, &path, tl, &json!({})), "not closed");
    // T5 task add, task edit.
    let path = format!("/api/intents/{i}/tasks");
    let new = json!({"kind": "implement", "title": "t", "text": "do it", "line": l2});
    refused_but(&fx, &s, &user, &path, &new, &lead, "T5");
    let t = ok(post(s.port, &path, tl, &new));
    let t1 = t["task"]["id"].as_str().unwrap().to_string();
    assert_eq!((t["task"]["kind"].clone(), t["task"]["state"].clone(), t["task"]["line"].clone(), t["task"]["agent"].clone()), (json!("implement"), json!("todo"), json!(l2), Value::Null));
    refused_in_state(post(s.port, &path, tl, &json!({"kind": "implement", "title": "b", "text": "x", "line": l2, "blind": true})), "a review, tests, research or design task");
    assert_eq!(post(s.port, &path, tl, &json!({"kind": "chore", "title": "b", "text": "x"})).code(), "http.bad_body");
    let path = format!("/api/tasks/{t1}/edit");
    refused_but(&fx, &s, &user, &path, &json!({"title": "t2"}), &lead, "T5");
    assert_eq!(ok(post(s.port, &path, tl, &json!({"title": "t2"})))["task"]["title"], json!("t2"));
    // T6 task assign.
    let w = fx.worker_id.as_str();
    let path = format!("/api/tasks/{t1}/assign");
    refused_but(&fx, &s, &user, &path, &json!({"agent": w}), &lead, "T6");
    assert_eq!(ok(post(s.port, &path, tl, &json!({"agent": w})))["task"]["agent"], json!(w));
    refused_in_state(post(s.port, &format!("/api/tasks/{}/assign", fx.gate.as_str()), tl, &json!({"agent": w})), "a gate is the user's");
    // T6a task assign --new: a blind review's worker made for it.
    let review = ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "review", "title": "r", "text": "look", "line": l2, "blind": true, "reviews": t1})))["task"]["id"].as_str().unwrap().to_string();
    let path = format!("/api/tasks/{review}/assign-new");
    let new = json!({"name": "reviewer-two", "harness": "claude"});
    refused_but(&fx, &s, &user, &path, &new, &lead, "T6a");
    // A name is read by a person, beside workriver's own words: by either way in it is one short
    // line, its words with a single space between them, and is nobody else's, in the page's three
    // languages. A joiner alone is none; one within a name stays.
    let long = "n".repeat(41);
    for path in [path.clone(), format!("/api/intents/{i}/agents")] {
        for name in ["", " ", "\u{200d}", "two\nlines", "two\u{2028}lines", "two\u{2029}lines", "a\tb", "fire\u{202e}xof", "user\u{200b}", long.as_str(), "workriver", "User", "YOU", "human", "Manager", "teamlead", "builder ", " builder", "builder\u{a0}", "two  words", "two\u{a0}words", "two\u{3000}words", "你", "あなた", "マネージャー", "チームリード"] {
            refused_in_state(post(s.port, &path, tl, &json!({"name": name, "harness": "claude"})), "A worker's name is one line of 1 to 40 characters with something to read in it: words with a single space between them, none of the signs workriver takes out of a message (zero-width spaces, direction marks), and not workriver, user, you, human, manager, teamlead, 你, あなた, マネージャー or チームリード.");
        }
    }
    let a = ok(post(s.port, &path, tl, &new));
    let made = a["agent"].as_str().unwrap().to_string();
    assert_eq!(a["task"]["agent"], json!(made), "{a}");
    let row = agent_row(&s, &user, &made);
    assert_eq!((row["role"].clone(), row["blind"].clone(), row["name"].clone(), row["started_by"].clone()), (json!("worker"), json!(review), json!("reviewer-two"), json!({"kind": "agent", "agent": fx.team.lead.id.as_str()})));
    refused_in_state(post(s.port, &path, tl, &json!({"name": "reviewer-three", "harness": "claude"})), "not a blind task waiting for its worker");
    refused_in_state(post(s.port, &format!("/api/tasks/{t1}/assign-new"), tl, &json!({"name": "reviewer-four", "harness": "claude"})), "not a blind task waiting for its worker");
    // T7 task drop.
    let path = format!("/api/tasks/{t1}/drop");
    let why = json!({"reason": "superseded"});
    // The other intent's teamlead too: T7 is of its own intent's tasks.
    // A worker drops only a gate it put before a task.
    refused_but(&fx, &s, &user, &path, &why, &["the teamlead", "the user", "the other intent's teamlead", "the worker", "the other intent's worker"], "W38,T7,T7a");
    for worker in [&fx.worker, &fx.other_worker] {
        assert_eq!(post(s.port, &path, worker, &why).json()["refused"]["params"]["row"], json!("T7a"));
    }
    assert_eq!(post(s.port, &path, &fx.other_teamlead, &why).status, 403);
    // A command line of an earlier build sends no reason.
    refused_in_state(post(s.port, &path, tl, &json!({})), "dropping a task needs a reason: `workriver task drop TASK --reason WHY`");
    let a = ok(post(s.port, &path, tl, &why));
    assert_eq!((a["task"]["state"].clone(), a["task"]["dropped"]["by"].clone(), a["task"]["dropped"]["why"].clone()), (json!("dropped"), json!(fx.team.lead.id.as_str()), json!("superseded")), "{a}");
    refused_in_state(post(s.port, &path, tl, &why), "Dropped");
}

/// W38, W39: the user drops a task and adds to one and to a finding, by the session alone; the
/// reason, the files and whose they are come back with the task.
#[test]
fn the_user_drops_a_task_and_adds_to_what_is_asked() {
    let (fx, s, user) = served();
    let (tl, i) = (&fx.teamlead, fx.team.intent.as_str());
    let t = ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "implement", "title": "t", "text": "x", "line": fx.line})))["task"]["id"].as_str().unwrap().to_string();
    let t = TaskId::parse(&t).unwrap();
    let (drop, notes) = (format!("/api/tasks/{t}/drop"), format!("/api/tasks/{t}/notes"));
    // Who acts is the session's: a request that names someone is no request.
    for (path, body) in [(&drop, json!({"reason": "x", "by": "user"})), (&notes, json!({"text": "x", "by": "user"}))] {
        for who in [tl, &user] {
            assert_eq!(post(s.port, path, who, &body).code(), "http.bad_body");
        }
    }
    let sent = write_with_files(s.port, &user, &t, "notes", &json!({"text": "as in the picture"}), &[("a.png", b"png")]);
    let note = &ok(sent)["task"]["notes"][0];
    assert_eq!((note["by"].clone(), note["text"].clone()), (json!("user"), json!("as in the picture")), "{note}");
    let read = ok(get(s.port, &format!("/api/tasks/{t}"), tl))["task"]["notes"][0].clone();
    assert_eq!(read["files"][0]["name"], json!("a.png"), "the teamlead sees its file: {read}");
    let a = ok(post(s.port, &drop, &user, &json!({"reason": "done elsewhere"})));
    assert_eq!((a["task"]["dropped"]["by"].clone(), a["task"]["dropped"]["why"].clone(), a["task"]["dropped"]["at"].is_string()), (json!("user"), json!("done elsewhere"), true), "{a}");
    // Refused, no file of it is stored.
    let had = files_on_disk(&fx);
    let late = write_with_files(s.port, &user, &t, "notes", &json!({"text": "late"}), &[("b.png", b"other")]);
    assert_eq!((late.status, files_on_disk(&fx)), (422, had), "{}", late.body);
    // On a finding, by the user as by its reviewer.
    let b = fx.blind_task.as_str();
    ok(post(s.port, &format!("/api/tasks/{b}/start"), &fx.blind, &json!({})));
    let a = ok(post(s.port, &format!("/api/tasks/{b}/deliver"), &fx.blind, &json!({"note": "seen", "findings": [{"level": "p1", "text": "x", "impact": "y", "places": ["a.rs"]}], "reviewed_sha": sha("a1")})));
    let path = format!("/api/findings/{}/notes", a["findings_made"][0].as_str().unwrap());
    for who in [&fx.manager, &fx.worker, &fx.other_worker, &fx.other_teamlead] {
        assert_eq!(post(s.port, &path, who, &json!({"text": "n"})).status, 403);
    }
    let _ = ok(post(s.port, &path, &user, &json!({"text": "on tablets too"})));
    let shown = |who: &str| ok(get(s.port, &format!("/api/tasks/{b}"), who))["task"]["findings"][0]["notes"].clone();
    assert_eq!((shown(&user)[0]["by"].clone(), shown(&fx.blind)), (json!("user"), Value::Null), "not to the blind reviewer");
}

#[test]
fn t8_to_t11_a_tasks_work_through_http() {
    let (fx, s, user) = served();
    let (tl, wk) = (&fx.teamlead, &fx.worker);
    let i = fx.team.intent.as_str();
    let task = |title: &str| ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "implement", "title": title, "text": "x", "line": fx.line})))["task"]["id"].as_str().unwrap().to_string();
    let t = task("worked");
    ok(post(s.port, &format!("/api/tasks/{t}/assign"), tl, &json!({"agent": fx.worker_id.as_str()})));
    // T8 task start: the worker's own task; the teamlead takes only its own or an unassigned one.
    let path = format!("/api/tasks/{t}/start");
    refused_but(&fx, &s, &user, &path, &json!({}), &["the worker"], "T8");
    assert_eq!(ok(post(s.port, &path, wk, &json!({})))["task"]["state"], json!("doing"));
    refused_in_state(post(s.port, &path, wk, &json!({})), "not a task to start");
    let free = task("free");
    let mine = ok(post(s.port, &format!("/api/tasks/{free}/start"), tl, &json!({})));
    assert_eq!((mine["task"]["state"].clone(), mine["task"]["agent"].clone()), (json!("doing"), json!(fx.team.lead.id.as_str())));
    // T10 evidence and notes: the worker on its task, the teamlead on any of its intent.
    let path = format!("/api/tasks/{t}/evidence");
    let e = json!({"command": "cargo test", "result": "12 passed"});
    refused_but(&fx, &s, &user, &path, &e, &["the worker", "the teamlead"], "T10");
    let a = ok(post(s.port, &path, wk, &e));
    assert_eq!((a["task"]["evidence"][0]["result"].clone(), a["task"]["evidence"][0]["by"].clone(), a["evidence_made"].clone()), (json!("12 passed"), json!(fx.worker_id.as_str()), a["task"]["evidence"][0]["id"].clone()), "{a}");
    let path = format!("/api/tasks/{t}/notes");
    for (who, row) in [(&fx.manager, "W39,T10"), (&fx.blind, "T10"), (&fx.other_worker, "T10"), (&fx.other_teamlead, "T10")] {
        let r = post(s.port, &path, who, &json!({"text": "n"}));
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{}", r.body);
    }
    let a = ok(post(s.port, &path, tl, &json!({"text": "from the lead"})));
    assert_eq!(a["task"]["notes"][0]["text"], json!("from the lead"), "{a}");
    let dropped = task("dropped");
    ok(post(s.port, &format!("/api/tasks/{dropped}/drop"), tl, &json!({"reason": "x"})));
    refused_in_state(post(s.port, &format!("/api/tasks/{dropped}/notes"), tl, &json!({"text": "n"})), "is dropped");
    // T9 task deliver: the worker its task; the teamlead only one whose agent it is.
    let path = format!("/api/tasks/{t}/deliver");
    refused_but(&fx, &s, &user, &path, &json!({"note": "done"}), &["the worker"], "T9");
    let a = ok(post(s.port, &path, wk, &json!({"note": "done"})));
    assert_eq!((a["task"]["state"].clone(), a["task"]["delivery_note"].clone()), (json!("delivered"), json!("done")), "{a}");
    refused_in_state(post(s.port, &path, wk, &json!({"note": "again"})), "not doing");
    // The blind reviewer starts and delivers its review, with a finding.
    let b = fx.blind_task.as_str();
    assert_eq!(ok(post(s.port, &format!("/api/tasks/{b}/start"), &fx.blind, &json!({})))["task"]["state"], json!("doing"));
    let a = ok(post(s.port, &format!("/api/tasks/{b}/deliver"), &fx.blind, &json!({"note": "seen", "findings": [{"level": "p1", "text": "it breaks", "impact": "still", "places": ["a.rs"]}], "reviewed_sha": sha("a1")})));
    let finding = a["findings_made"][0].as_str().unwrap().to_string();
    assert_eq!(a["task"]["state"], json!("delivered"), "{a}");
    // T11 finding decide.
    let path = format!("/api/findings/{finding}/decide");
    refused_but(&fx, &s, &user, &path, &json!({"decision": "accepted"}), &["the teamlead", "the user", "the other intent's teamlead"], "W36,T11");
    let other = post(s.port, &path, &fx.other_teamlead, &json!({"decision": "accepted", "note": "n"}));
    assert_eq!((other.status, other.json()["refused"]["params"]["row"].clone()), (403, json!("T11")), "{}", other.body);
    let f = ok(post(s.port, &path, tl, &json!({"decision": "accepted", "note": "fix it"})));
    assert_eq!((f["finding"]["state"].clone(), f["finding"]["decided_note"].clone(), f["finding"]["level"].clone()), (json!("accepted"), json!("fix it"), json!("p1")), "{f}");
    refused_in_state(post(s.port, &path, tl, &json!({"decision": "rejected"})), "not open");
    assert_eq!(post(s.port, &path, tl, &json!({"decision": "open"})).code(), "http.bad_body");
    // W36: whose it is comes from the session; a request that names another is no request.
    assert_eq!(f["finding"]["decided_by"], json!(fx.team.lead.id.as_str()));
    assert_eq!(post(s.port, &path, tl, &json!({"decision": "rejected", "note": "x", "decided_by": "user"})).code(), "http.bad_body");
    let fix = ok(post(s.port, &format!("/api/intents/{}/tasks", fx.team.intent.as_str()), tl, &json!({"kind": "implement", "title": "fix", "text": "fix it", "line": fx.line, "causes": [finding]})))["task"]["id"].as_str().unwrap().to_string();
    let f = ok(post(s.port, &path, &user, &json!({"decision": "rejected"})));
    // The teamlead is told which work was made for it and how far it is; the blind reviewer, who
    // reads its review's thread still, finds neither there nor by the message's id.
    let (id, text): (String, String) = store(&fx).query_row("SELECT id, text FROM message WHERE record_kind = 'finding_decided'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(text.contains(&format!("{fix} (todo)")), "{text}");
    assert_eq!((get(s.port, &format!("/api/messages/{id}"), tl).status, get(s.port, &format!("/api/messages/{id}"), &fx.blind).status), (200, 403));
    let root = ok(get(s.port, &format!("/api/tasks/{b}"), &fx.blind))["task"]["thread_root"].as_str().unwrap().to_string();
    let read = ok(get(s.port, &format!("/api/chat?place=intent:{}&root={root}", fx.team.intent.as_str()), &fx.blind)).to_string();
    assert!(read.contains("it breaks") && !read.contains(&fix) && !read.contains(&id), "{read}");
    assert_eq!((f["finding"]["state"].clone(), f["finding"]["decided_by"].clone(), f["finding"]["decided_before"].clone()), (json!("rejected"), json!("user"), json!("accepted")), "{f}");
}

/// W37 and its list, the to-dos' last group: the user's acts, by the session alone; the list is
/// the user's and the project's manager's (R21).
#[test]
fn w37_findings_put_off_are_listed_done_together_or_dropped_by_the_user() {
    let (fx, s, user) = served();
    let (tl, b, i) = (&fx.teamlead, fx.blind_task.as_str(), fx.team.intent.as_str());
    ok(post(s.port, &format!("/api/tasks/{b}/start"), &fx.blind, &json!({})));
    let found = |level: &str| json!({"level": level, "text": format!("a {level}"), "impact": "still", "places": ["a.rs"]});
    let a = ok(post(s.port, &format!("/api/tasks/{b}/deliver"), &fx.blind, &json!({"note": "seen", "findings": [found("p2"), found("p1"), found("p3")], "reviewed_sha": sha("a1")})));
    let made: Vec<&str> = a["findings_made"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    for f in &made[..2] {
        ok(post(s.port, &format!("/api/findings/{f}/decide"), tl, &json!({"decision": "deferred", "note": "later"})));
    }
    let list = format!("/api/projects/{}/put-off", fx.w.project.as_str());
    let shown = |who: &str| {
        let all = ok(get(s.port, &list, who));
        let of = all["intents"].as_array().unwrap();
        assert_eq!((of.len(), of[0]["id"].clone()), (1, json!(i)), "their intent, once");
        all["items"].as_array().unwrap().iter().map(|x| (x["finding"]["name"].as_str().unwrap().to_string(), x["finding"]["state"].as_str().unwrap().to_string(), of[0]["takes"] == json!(true), x["intent"] == json!(i))).collect::<Vec<_>>()
    };
    let row = |name: &str, state: &str| (name.to_string(), state.to_string(), true, true);
    assert_eq!(shown(&user), [row("P1-1", "deferred"), row("P2-1", "deferred")], "the highest first; an open one is not here");
    // A long title is in the answer once.
    let titled = |title: &str| ok(post(s.port, &format!("/api/intents/{i}/edit"), &user, &json!({"title": title})));
    titled(&"t".repeat(900 * 1024));
    let size = get(s.port, &list, &user).body.len();
    assert!((900 * 1024..1000 * 1024).contains(&size), "{size}");
    titled("short");
    assert_eq!(get(s.port, &format!("/api/projects/{}/put-off", workriver::ids::ProjectId::new()), &user).status, 404);
    for who in [tl, &fx.blind] {
        assert_eq!(get(s.port, &list, who).status, 403);
    }
    let (picked, dropped) = (json!({"findings": [made[1]]}), json!({"findings": [made[0]], "reason": "obsolete"}));
    for (path, body) in [("/api/findings/together", &picked), ("/api/findings/drop", &dropped)] {
        refused_but(&fx, &s, &user, path, body, &["the user"], "W37");
        // Who acts is the session's: a request that names someone is no request.
        let mut named = body.clone();
        named["by"] = json!("user");
        assert_eq!(post(s.port, path, tl, &named).code(), "http.bad_body");
    }
    assert_eq!(ok(post(s.port, "/api/findings/together", &user, &picked)), json!({"items": [made[1]], "sent": true}));
    assert_eq!(ok(post(s.port, "/api/findings/together", &user, &picked)), json!({"items": [made[1]], "sent": false}));
    ok(post(s.port, "/api/findings/drop", &user, &dropped));
    assert_eq!(shown(&user), [row("P1-1", "scheduled")]);
    // The blind reviewer reads its thread still: the message names a task of its own, in the channel, not to it.
    let read = ok(get(s.port, &format!("/api/tasks/{b}"), &user))["task"]["findings"].clone();
    assert_eq!((read[0]["state"].clone(), read[0]["decided_by"].clone(), read[0]["decided_note"].clone(), read[0]["decided_before"].clone()), (json!("dropped"), json!("user"), json!("obsolete"), json!("deferred")));
    // Whose the open one is to decide calls the user, by one row and one number.
    let needs = || ok(get(s.port, "/api/needs", &user))["findings"].clone();
    assert_eq!(needs(), json!([]));
    ok(post(s.port, &format!("/api/intents/{i}/edit"), &user, &json!({"findings": "user"})));
    let row = &needs()[0];
    assert_eq!((row["task"].clone(), row["open"].clone(), row["suggested"].clone(), row["finding"].clone(), row["blind"].clone()), (json!(b), json!([0, 0, 1]), json!(0), json!(made[2]), json!(true)));
}

#[test]
fn t12_to_t13a_merges_through_http() {
    let (fx, s, user) = served();
    let tl = &fx.teamlead;
    let lead = ["the teamlead"];
    let a = fx.requests[0].as_str();
    // T13 merge withdraw.
    let path = format!("/api/merge-requests/{a}/withdraw");
    refused_but(&fx, &s, &user, &path, &json!({}), &lead, "T13");
    assert_eq!(ok(post(s.port, &path, tl, &json!({})))["merge_request"]["state"], json!("withdrawn"));
    refused_in_state(post(s.port, &path, tl, &json!({})), "is withdrawn");
    // T12 merge request: the closed line again; never an open line.
    let path = format!("/api/lines/{}/merge-requests", fx.line.as_str());
    let new = json!({"branch": "feat/x", "head_sha": sha("a2")});
    refused_but(&fx, &s, &user, &path, &new, &lead, "T12");
    let r = ok(post(s.port, &path, tl, &new));
    let b = r["merge_request"]["id"].as_str().unwrap().to_string();
    assert_eq!((r["merge_request"]["state"].clone(), r["merge_request"]["head_sha"].clone(), r["merge_request"]["line"].clone()), (json!("requested"), json!(sha("a2")), json!(fx.line.as_str())), "{r}");
    let open = ok(post(s.port, &format!("/api/intents/{}/lines", fx.team.intent.as_str()), tl, &json!({"title": "open", "repository": fx.w.remote, "branch": "feat/open", "base": "main"})))["line"]["id"].as_str().unwrap().to_string();
    refused_in_state(post(s.port, &format!("/api/lines/{open}/merge-requests"), tl, &new), "not closed");
    // T13a merge done, merge failed.
    let path = format!("/api/merge-requests/{b}/done");
    let done = json!({"sha": sha("m1"), "how": "fast_forward"});
    refused_but(&fx, &s, &user, &path, &done, &lead, "T13a");
    let r = ok(post(s.port, &path, tl, &done));
    assert_eq!(r["merge_request"]["result"]["outcome"], json!({"merged": {"sha": sha("m1"), "how": "fast_forward"}}), "{r}");
    // The same result again records nothing more; another is refused.
    assert_eq!(ok(post(s.port, &path, tl, &done))["merge_request"]["result"], r["merge_request"]["result"]);
    refused_in_state(post(s.port, &path, tl, &json!({"sha": sha("m9"), "how": "fast_forward"})), "has a result already");
    let path = format!("/api/merge-requests/{a}/failed");
    refused_but(&fx, &s, &user, &path, &json!({"text": "conflict"}), &lead, "T13a");
    refused_in_state(post(s.port, &path, tl, &json!({"text": "conflict"})), "is withdrawn");
    assert_eq!(post(s.port, &format!("/api/merge-requests/{b}/done"), tl, &json!({"sha": sha("m1"), "how": "squash"})).code(), "http.bad_body");
}

#[test]
fn t14_to_t17_and_t1_a_teamleads_agents_and_its_finish_through_http() {
    let mut stopped = None;
    let fx = Fx::with(|w, team, _| {
        let (a, _) = w.worker(team, &model("claude", None));
        // Of before a worker's name had a rule: it keeps the one it has.
        let mut row = w.n.row_of(&a.id);
        row.name = "User".into();
        w.n.put_row(&row);
        w.n.set_life(&a.id, "stopped", false);
        stopped = Some(a.id);
    });
    let stopped = stopped.unwrap().as_str().to_string();
    let (fx, s, user) = serve_fx(fx);
    let tl = &fx.teamlead;
    let i = fx.team.intent.as_str();
    let lead = ["the teamlead"];
    // T1 team finish is the intent's teamlead's (asked first, while every caller still holds
    // its token: T16 below closes the worker).
    let finish = format!("/api/intents/{}/finish", fx.other.intent.as_str());
    refused_but(&fx, &s, &user, &finish, &json!({"handoff": "all done"}), &["the other intent's teamlead"], "T1");
    // T14 agent start: a worker of the intent, with a harness installed here.
    let path = format!("/api/intents/{i}/agents");
    let name = format!("second 名\u{200d}{}", "名".repeat(31));
    assert_eq!((name.chars().count(), name.len() > 90), (40, true), "characters count, not bytes");
    let new = json!({"name": name, "harness": "claude"});
    refused_but(&fx, &s, &user, &path, &new, &lead, "T14");
    let a = ok(post(s.port, &path, tl, &new));
    assert_eq!((a["agent"]["role"].clone(), a["agent"]["intent"].clone(), a["agent"]["name"].clone(), a["agent"]["blind"].clone()), (json!("worker"), json!(i), json!(name), Value::Null), "{a}");
    refused_in_state(post(s.port, &path, tl, &new), "is taken");
    refused_in_state(post(s.port, &path, tl, &json!({"name": "third", "harness": "nothing-here"})), r#"Harness "nothing-here" has not been added on this machine. Harnesses available: claude, codex"#);
    // T15 agent stop: a turn of a worker of the intent.
    let w = fx.worker_id.as_str();
    let row = agent_row(&s, &user, w);
    let (g, turn) = (row["generation"].as_u64().unwrap(), row["turn"].as_u64().unwrap());
    let path = format!("/api/agents/{w}/stop");
    let stop = json!({"generation": g, "turn": turn});
    // The user stops on this route too, by W28 (its own test): every other caller is T15's.
    refused_but(&fx, &s, &user, &path, &stop, &["the teamlead", "the user"], "T15");
    let a = ok(post(s.port, &path, tl, &stop));
    assert!(a["stopping"].is_object() && a["agent"]["id"] == json!(w), "{a}");
    // T17 agent resume: a stopped worker; once resumed it is not stopped any more.
    let path = format!("/api/agents/{stopped}/resume");
    refused_but(&fx, &s, &user, &path, &json!({}), &lead, "T17");
    let before = agent_row(&s, &user, &stopped)["generation"].as_u64().unwrap();
    let a = ok(post(s.port, &path, tl, &json!({})));
    assert_eq!((a["generation"].as_u64(), a["agent"]["id"].clone(), a["agent"]["name"].clone()), (Some(before + 1), json!(stopped), json!("User")), "{a}");
    refused_in_state(post(s.port, &path, tl, &json!({})), "not stopped");
    // T16 agent close: the generation named, then its close is told to the sidecar, which
    // carries it out.
    let path = format!("/api/agents/{w}/close");
    // The user closes on this route too, by W29 (its own test): every other caller is T16's.
    refused_but(&fx, &s, &user, &path, &json!({"generation": g}), &["the teamlead", "the user"], "T16");
    refused_in_state(post(s.port, &path, tl, &json!({"generation": g + 5})), &format!("has no generation {}", g + 5));
    let a = ok(post(s.port, &path, tl, &json!({"generation": g})));
    assert_eq!(a["closing"], json!("waits"), "{a}");
    let until = Instant::now() + Duration::from_secs(30);
    while agent_row(&s, &user, w)["state"] != json!("closed") {
        assert!(Instant::now() < until, "the close was not carried out: {}", agent_row(&s, &user, w));
        std::thread::sleep(Duration::from_millis(100));
    }
    // T1 team finish, on the second intent: refused while its worker lives, then while its
    // request has no result; done once neither holds.
    let o = fx.other.intent.as_str();
    let otl = &fx.other_teamlead;
    let path = format!("/api/intents/{o}/finish");
    refused_in_state(post(s.port, &path, otl, &json!({"handoff": "all done"})), "is not closed");
    let ow = ok(get(s.port, &format!("/api/agents?project={}&intent={o}&state=live", fx.w.project.as_str()), &user))["items"].as_array().unwrap().iter().find(|a| a["role"] == json!("worker")).unwrap().clone();
    let ow_id = ow["id"].as_str().unwrap().to_string();
    ok(post(s.port, &format!("/api/agents/{ow_id}/close"), otl, &json!({"generation": ow["generation"]})));
    let until = Instant::now() + Duration::from_secs(30);
    while agent_row(&s, &user, &ow_id)["state"] != json!("closed") {
        assert!(Instant::now() < until, "the close was not carried out: {}", agent_row(&s, &user, &ow_id));
        std::thread::sleep(Duration::from_millis(100));
    }
    refused_in_state(post(s.port, &path, otl, &json!({"handoff": "all done"})), "has no result");
    ok(post(s.port, &format!("/api/merge-requests/{}/done", fx.requests[1].as_str()), otl, &json!({"sha": sha("q2"), "how": "merge_commit"})));
    let f = ok(post(s.port, &path, otl, &json!({"handoff": "all done"})));
    assert_eq!((f["team"]["state"].clone(), f["team"]["intent"].clone(), f["handoff"].is_string()), (json!("finished"), json!(o), true), "{f}");
    // A finished team: nothing of T1, T2, T5, T12 or T14 is done for it any more.
    for (path, body) in [
        (format!("/api/intents/{o}/finish"), json!({"handoff": "again"})),
        (format!("/api/intents/{o}/lines"), json!({"title": "late", "repository": fx.w.remote, "branch": "feat/late", "base": "main"})),
        (format!("/api/intents/{o}/tasks"), json!({"kind": "implement", "title": "late", "text": "x", "line": fx.line})),
        (format!("/api/intents/{o}/agents"), json!({"name": "late", "harness": "claude"})),
    ] {
        let a = post(s.port, &path, otl, &body);
        assert_eq!((a.status, a.code()), (422, "work.team_not_working".to_string()), "{path}");
    }
}

/// A delivery's note is a message to the teamlead: its fake harness reads it as its script,
/// so a note of `call` lines is what the teamlead's command line would do.
fn tell_the_teamlead(fx: &Fx, s: &Serve, calls: &[String]) {
    let (tl, i) = (&fx.teamlead, fx.team.intent.as_str());
    let t = ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "implement", "title": "carrier", "text": "x", "line": fx.line})))["task"]["id"].as_str().unwrap().to_string();
    ok(post(s.port, &format!("/api/tasks/{t}/assign"), tl, &json!({"agent": fx.worker_id.as_str()})));
    ok(post(s.port, &format!("/api/tasks/{t}/start"), &fx.worker, &json!({})));
    ok(post(s.port, &format!("/api/tasks/{t}/deliver"), &fx.worker, &json!({"note": format!("done; now:\n{}", calls.join("\n"))})));
}

/// Waits for `what` of the task `id` as the user reads it.
fn task_until(s: &Serve, user: &str, id: &str, what: &str, f: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let t = task_row(s, user, id);
        if f(&t) {
            return t;
        }
        assert!(Instant::now() < until, "{what}: {t}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn lead_launch(fx: &Fx) -> Value {
    serde_json::from_slice(&std::fs::read(fx.data.join("agents").join(fx.team.lead.id.as_str()).join("launch.json")).unwrap()).unwrap()
}

fn machine_port(fx: &Fx, s: &Serve) -> u16 {
    let launch = lead_launch(fx);
    assert_ne!(launch["port"], s.port);
    assert_eq!(launch["daemon"], format!("ws://127.0.0.1:{}/api/sidecar", launch["port"]));
    launch["port"].as_u64().unwrap() as u16
}

fn kept(port: u16, token: &str, number: &[&str], exit: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_workriver")).arg("kept").args(number)
        .env("WORKRIVER_PORT", port.to_string()).env("WORKRIVER_TOKEN", token).output().unwrap();
    let (text, error) = (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap());
    assert!(token.is_empty() || (!text.contains(token) && !error.contains(token)));
    assert_eq!(out.status.code(), Some(exit), "{error}");
    if exit == 0 { assert!(error.is_empty()); text } else { assert!(text.is_empty()); error }
}

#[test]
fn kept_recent_requests_once_and_stops_on_a_closed_pipe() {
    for closed in [false,true] {
        let listener = TcpListener::bind(("127.0.0.1",0)).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_workriver"));
        cmd.arg("kept").env("WORKRIVER_PORT",listener.local_addr().unwrap().port().to_string())
            .env("WORKRIVER_TOKEN",workriver::access::Secret::sample().expose())
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        if closed {
            let (reader, writer) = std::io::pipe().unwrap();
            drop(reader);
            cmd.stdout(writer);
        }
        let child = cmd.spawn().unwrap();
        let mut stream = listener.accept().unwrap().0;
        let mut lines = std::io::BufReader::new(&stream).lines();
        let request = lines.next().unwrap().unwrap();
        for line in lines { if line.unwrap().is_empty() { break } }
        let body = r#"[[2,"/api/chat/post"],[1,"/api/chat/post"]]"#;
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        drop(stream);
        drop(listener);
        let out = child.wait_with_output().unwrap();
        assert_eq!(request, "GET /api/kept HTTP/1.1");
        assert_eq!(out.status.code(),Some(0),"{}",String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty());
        if !closed { assert_eq!(out.stdout,b"2 /api/chat/post\n1 /api/chat/post\n"); }
    }
}

#[test]
fn kept_reports_a_local_output_failure() {
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let body = json!({"place":format!("intent:{}",fx.team.intent),"to":"human","text":"test"});
    assert_eq!(ok(post(port,"/api/chat/post",&fx.teamlead,&body))["seq"],1);
    // A datagram socket without a destination fails a write without a broken pipe.
    let fd = std::os::fd::OwnedFd::from(std::os::unix::net::UnixDatagram::unbound().unwrap());
    let out = Command::new(env!("CARGO_BIN_EXE_workriver")).args(["kept","1"])
        .env("WORKRIVER_PORT",port.to_string()).env("WORKRIVER_TOKEN",&fx.teamlead)
        .stdout(fd).output().unwrap();
    let error = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(),Some(5),"{error}");
    assert!(error.starts_with("cannot write to standard output: "),"{error}");
}

#[test]
fn kept_refuses_the_same_number_before_and_after_another_agent_writes_it() {
    let (fx,s,_) = served_up();
    let port = machine_port(&fx,&s);
    let lookup = || get(port,"/api/kept/1",&fx.teamlead);
    let missing = lookup();
    let before = kept(port,&fx.teamlead,&["1"],1);
    let body = json!({"place":format!("intent:{}",fx.other.intent),"to":"human","text":"test"});
    assert_eq!(ok(post(port,"/api/chat/post",&fx.other_teamlead,&body))["seq"],1);
    let other = lookup();
    assert_eq!((missing.status,other.status),(404,404));
    assert_eq!(missing.body,other.body);
    assert_eq!(missing.json(),json!({"refused":{
        "kind":"not_found","code":"kept.unknown","params":{},
        "message":"no command 1 of yours is kept on this machine"
    }}));
    assert_eq!(kept(port,&fx.teamlead,&[],0),"");
    assert_eq!(kept(port,&fx.teamlead,&["1"],1),before);
    assert_eq!(before,"refused (not_found, kept.unknown): no command 1 of yours is kept on this machine\n");
}

#[test]
fn kept_needs_its_own_credential_and_distinguishes_a_failed_connection() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    assert!(kept(port,&user,&[],1).contains("your token ended: stop."));
    assert!(kept(port,&fx.teamlead,&["1"],1).contains("refused"));
    kept(port,&fx.teamlead,&["0"],2);
    let out = Command::new(env!("CARGO_BIN_EXE_workriver")).arg("kept")
        .env_remove("WORKRIVER_TOKEN").env("WORKRIVER_HOME",&fx.data)
        .env("WORKRIVER_PORT",s.port.to_string()).output().unwrap();
    assert_eq!(out.status.code(),Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("this command is for an agent workriver started; the user acts on the page"));
    let unused = std::net::TcpListener::bind(("127.0.0.1",0)).unwrap().local_addr().unwrap().port();
    assert!(kept(unused,&fx.teamlead,&[],3).contains("not reached: nothing was sent."));
}

#[test]
fn kept_recent_across_starts() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let id = &fx.team.lead.id;
    let first = agent_row(&s,&user,id.as_str())["generation"].as_u64().unwrap() as u32;
    assert_eq!(kept(port,&fx.teamlead,&[],0),"");
    let path = "/api/chat/post";
    let mine = json!({"place":format!("intent:{}",fx.team.intent),"to":"human","text":"not in the receipt"});
    let other = json!({"place":format!("intent:{}",fx.other.intent),"to":"human","text":"another"});
    for n in 1..=11 {
        assert_eq!(ok(post(port,path,&fx.teamlead,&mine))["seq"],2*n-1);
        assert_eq!(ok(post(port,path,&fx.other_teamlead,&other))["seq"],2*n);
    }
    drop(s);
    let s = Serve::start(&fx.data);
    let token = settled(&s,&session(&s),id,first);
    let port = machine_port(&fx,&s);
    for n in 12..=22 {
        assert_eq!(ok(post(port,path,&token,&mine))["seq"],n+11);
    }
    let expected: Vec<_> = (23..=33).rev().chain((5..=21).rev().step_by(2)).map(|n| (n,path)).collect();
    assert_eq!(kept(port,&token,&[],0),expected.iter().map(|(n,p)| format!("{n} {p}\n")).collect::<String>());
    assert_eq!(ok(get(port,"/api/kept",&token)),json!(expected));
    assert_eq!(ok(get(port,"/api/kept?after=999",&token)),json!(expected));
    let old = kept(port,&token,&["1"],0);
    assert!(old.starts_with(&format!("1 {path} start {first} ")) && !old.contains("not in the receipt"));
    assert_eq!(get(port,"/api/kept/2",&token).status,404);
}

#[test]
fn kept_recent_index() {
    use workriver::store::rusqlite::{Connection, OpenFlags};
    let (fx,_s,_) = served_up();
    let db = Connection::open_with_flags(fx.data.join("agents/machine.sqlite"),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let names: Vec<String> = db.prepare("SELECT name FROM pragma_index_info('command_agent') ORDER BY seqno").unwrap()
        .query_map([],|r|r.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    assert_eq!(names,["agent_id","seq"]);
}

#[test]
fn kept_lists_only_my_numbers_and_reads_the_whole_saved_result() {
    let (fx,s,user) = served_up();
    let port = machine_port(&fx,&s);
    let review = ok(post(s.port,&format!("/api/intents/{}/tasks",fx.team.intent),&fx.teamlead,
        &json!({"kind":"review","title":"review","text":"x","line":fx.line,"reviews":fx.implement.as_str()})));
    let b = review["task"]["id"].as_str().unwrap();
    let start = format!("/api/tasks/{b}/start");
    assert_eq!(ok(post(port,&start,&fx.teamlead,&json!({})))["seq"],1);
    let body = json!({"note":"private note","reviewed_sha":sha("a1"),"findings":vec![json!({"level":"p1","text":"x","impact":"i","places":["a"]});2000]});
    let answer = ok(post(port,&format!("/api/tasks/{b}/deliver"),&fx.teamlead,&body));
    let ids: Vec<String> = store(&fx).prepare("SELECT id FROM finding WHERE task_id=?1 ORDER BY no").unwrap()
        .query_map([b],|r| r.get(0)).unwrap().collect::<Result<_,_>>().unwrap();
    assert_eq!(ids.len(),2000);
    assert_eq!(answer["recorded"],json!(ids));
    let detail = kept(port,&fx.teamlead,&["2"],0);
    assert!(detail.len()>65536 && !detail.contains("private note"));
    assert!(detail.contains("/deliver") && detail.contains(&format!("{} bytes",body.to_string().len())));
    assert_eq!(detail.split_whitespace().filter(|word| word.len()==36).collect::<Vec<_>>(),ids);
    let message = json!({"place":format!("intent:{}",fx.other.intent),"to":"human","text":"private post"});
    let file = ok(post_files(port,&fx.other_teamlead,&message,&[("a\tb.txt",b"private bytes")]));
    let shown = kept(port,&fx.other_teamlead,&["3"],0);
    assert!(shown.contains("\"ab.txt\"") && !shown.contains("private") && shown.contains(file["recorded"].as_str().unwrap()));
    for n in 4..=23 {
        let a = ok(post(port,&start,&fx.teamlead,&json!({})));
        assert_eq!(a["seq"],n);
        assert!(a["refused"].is_string());
    }
    let list = kept(port,&fx.teamlead,&[],0);
    assert_eq!(list.lines().map(|l|l.split_whitespace().next().unwrap().parse::<i64>().unwrap()).collect::<Vec<_>>(),
        (4..=23).rev().collect::<Vec<_>>());
    assert!(kept(port,&fx.teamlead,&["4"],0).contains("refused"));
    assert_eq!(get(port,"/api/kept/3",&fx.teamlead).status,404);
    assert_eq!(get(port,"/api/kept",&user).status,401);
    assert!(!s.log().contains(&fx.teamlead) && !s.log().contains(&fx.other_teamlead));
}

#[test]
fn the_launched_port_keeps_a_write_while_the_data_service_is_down() {
    let (fx, mut s, _) = served_up();
    let port = lead_launch(&fx)["port"].as_u64().unwrap() as u16;
    let pid = s.child.id();
    let start = System.row(pid).unwrap().unwrap().start;
    assert!(runs(&System, pid, start).unwrap());
    s.pair.child.kill().unwrap();
    assert!(!s.pair.child.wait().unwrap().success());

    let body = json!({"place":format!("intent:{}",fx.team.intent),"to":"human","text":"offline"});
    assert_eq!(ok(post(port, "/api/chat/post", &fx.teamlead, &body)), json!({"kept":1}));
    let detail = kept(port, &fx.teamlead, &["1"], 0);
    assert!(detail.starts_with("1 /api/chat/post ") && !detail.contains("offline"));
    assert!(detail.ends_with(" no answer yet. It may already be recorded.\n"), "{detail}");
    assert!(!s.log().contains(&fx.teamlead));
}

#[test]
fn a_scripted_agents_call_is_authorized_as_that_agent() {
    let (fx, s, user) = served_up();
    let port = machine_port(&fx,&s);
    let (tl, i) = (&fx.teamlead, fx.team.intent.as_str());
    let free = ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "implement", "title": "free", "text": "x", "line": fx.line})))["task"]["id"].as_str().unwrap().to_string();
    tell_the_teamlead(&fx, &s, &[format!("call POST /api/tasks/{free}/start {{}}"), format!("call POST /api/tasks/{free}/evidence {{\"command\": \"make\", \"result\": \"ok\"}}")]);
    // The teamlead's own token started it, so the task is the teamlead's (T8: an unassigned
    // task becomes its own), and the evidence is by it.
    let lead = fx.team.lead.id.as_str();
    let t = task_until(&s, &user, &free, "the scripted teamlead's calls", |t| t["evidence"].as_array().is_some_and(|e| !e.is_empty()));
    assert_eq!((t["state"].clone(), t["agent"].clone(), t["evidence"][0]["by"].clone()), (json!("doing"), json!(lead), json!(lead)), "{t}");
    // The evidence can be visible before its answer reaches the machine. The
    // preceding call has already returned to the harness by then.
    assert_eq!(kept(port, tl, &[], 0), "2 /api/tasks/{id}/evidence\n1 /api/tasks/{id}/start\n");
    assert!(kept(port, tl, &["1"], 0).ends_with(" recorded\n"));
}

#[test]
fn is_refused_what_is_not_its_own() {
    let (fx, s, user) = served_up();
    let (tl, i) = (&fx.teamlead, fx.team.intent.as_str());
    // A task of the worker's: the teamlead never starts it (T8), nor delivers it (T9); a line
    // of another intent is not its to add (T2). Its note on the task, last, says the calls ran.
    let theirs = ok(post(s.port, &format!("/api/intents/{i}/tasks"), tl, &json!({"kind": "implement", "title": "theirs", "text": "x", "line": fx.line})))["task"]["id"].as_str().unwrap().to_string();
    ok(post(s.port, &format!("/api/tasks/{theirs}/assign"), tl, &json!({"agent": fx.worker_id.as_str()})));
    let o = fx.other.intent.as_str();
    let lines_before = ok(get(s.port, &format!("/api/intents/{o}"), &user))["lines"].as_array().unwrap().len();
    tell_the_teamlead(&fx, &s, &[
        format!("call POST /api/tasks/{theirs}/start {{}}"),
        format!("call POST /api/tasks/{theirs}/deliver {{\"note\": \"mine\"}}"),
        format!("call POST /api/intents/{o}/lines {{\"title\": \"not mine\", \"repository\": \"{}\", \"branch\": \"feat/not-mine\", \"base\": \"main\"}}", fx.w.remote),
        format!("call POST /api/tasks/{theirs}/notes {{\"text\": \"tried\"}}"),
    ]);
    let t = task_until(&s, &user, &theirs, "the scripted teamlead's last call", |t| t["notes"].as_array().is_some_and(|n| !n.is_empty()));
    assert_eq!((t["state"].clone(), t["agent"].clone(), t["notes"][0]["by"].clone()), (json!("todo"), json!(fx.worker_id.as_str()), json!(fx.team.lead.id.as_str())), "{t}");
    assert_eq!(ok(get(s.port, &format!("/api/intents/{o}"), &user))["lines"].as_array().unwrap().len(), lines_before);
    let port = machine_port(&fx,&s);
    for (n, route) in [("1","/api/tasks/{id}/start"), ("2","/api/tasks/{id}/deliver"), ("3","/api/intents/{id}/lines")] {
        let detail = kept(port, tl, &[n], 0);
        assert!(detail.starts_with(&format!("{n} {route} ")) && detail.contains(" refused: "), "{detail}");
    }
}

// --- approvals (R10, W27) ---

/// The worker's request, as the store holds it: its id and its card.
fn the_request(fx: &Fx) -> (String, String) {
    store(fx).query_row("SELECT id, card FROM approval", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

/// A card whose message names an approval that is not there is a broken store (500), as a task
/// card's is; the approval's own route still answers such an id as not found (404).
#[test]
fn an_approval_card_that_names_no_approval_is_a_broken_store() {
    let (fx, s, user) = serve_fx(Fx::with(|w, _, worker| w.n.ask(&worker.0.id, 1)));
    let (_, card) = the_request(&fx);
    let path = format!("/api/messages/{card}");
    assert_eq!(get(s.port, &path, &user).status, 200);
    let gone = ApprovalId::new();
    assert_eq!(store(&fx).execute("UPDATE message SET record_id = ?1 WHERE id = ?2", [gone.as_str(), card.as_str()]).unwrap(), 1);
    let a = get(s.port, &path, &user);
    assert_eq!(a.status, 500, "{}", a.body);
    assert_eq!(get(s.port, &format!("/api/approvals/{gone}"), &user).status, 404);
}

#[test]
fn an_approval_is_read_by_its_rows_answered_by_the_user_and_its_answer_reaches_the_stream() {
    let (fx, s, user) = serve_fx(Fx::with(|w, _, worker| w.n.ask(&worker.0.id, 1)));
    let (id, card) = the_request(&fx);
    let path = format!("/api/approvals/{id}");
    let whole = ok(get(s.port, &path, &user));
    let a = &whole["approval"];
    assert_eq!((a["state"].clone(), a["request"].clone(), a["card"].clone(), a["answers"].clone()), (json!("pending"), json!(1), json!(card), json!([])));
    assert_eq!(a["options"], json!([{"id": "accept", "label": null}, {"id": "decline", "label": null}]));
    assert!(a.get("expires").is_none(), "the sidecar's frame does not carry it (page.md 14.1)");
    // R10 over the route: the same base for whom it allows; 403 with its row for the rest.
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("the worker that raised it", &fx.worker)] {
        assert_eq!(ok(get(s.port, &path, token)), whole, "{who}");
    }
    for (who, token) in [("a blind reviewer", &fx.blind), ("another intent's worker", &fx.other_worker), ("another intent's teamlead", &fx.other_teamlead)] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("R10")), "{who}: {}", r.body);
    }
    // The card: R14's base, with the request as R10's part, on each route that carries it:
    // one message, a batch, a page of its channel.
    let place: String = store(&fx).query_row("SELECT intent_id FROM message WHERE id = ?1", [&card], |r| r.get(0)).unwrap();
    for (who, token) in [("the user", &user), ("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("the worker that raised it", &fx.worker)] {
        let one = ok(get(s.port, &format!("/api/messages/{card}"), token));
        assert_eq!((one["message"]["record"]["kind"].clone(), one["records"]["approvals"][&id].clone()), (json!("approval"), whole["approval"].clone()), "{who}");
        let batch = ok(get(s.port, &format!("/api/messages?ids={card}"), token));
        assert_eq!(batch["records"]["approvals"][&id], whole["approval"], "{who}: the batch");
        let page = ok(get(s.port, &format!("/api/chat?place=intent:{place}"), token));
        let shown = page["messages"].as_array().unwrap().iter().find(|m| m["id"] == json!(card)).cloned().unwrap_or_else(|| panic!("{who}: the card is on the page"));
        assert_eq!((&shown["record"]["id"], &page["records"]["approvals"][&id]), (&whole["approval"]["id"], &whole["approval"]), "{who}: the page");
    }
    for (who, token) in [("another intent's worker", &fx.other_worker), ("another intent's teamlead", &fx.other_teamlead)] {
        assert_eq!(get(s.port, &format!("/api/messages/{card}"), token).status, 403, "{who}: R14 refuses the base");
    }
    // W27: the user's alone; a body that is not one of the two, and an option not offered, refused.
    let answer = format!("/api/approvals/{id}/answer");
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("the worker that raised it", &fx.worker)] {
        let r = post(s.port, &answer, token, &json!({"option": "accept"}));
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("W27")), "{who}: {}", r.body);
    }
    for body in [json!({}), json!({"option": "accept", "answer": {}}), json!({"option": 1})] {
        assert_eq!(post(s.port, &answer, &user, &body).code(), "http.bad_body", "{body}");
    }
    let r = post(s.port, &answer, &user, &json!({"option": "maybe"}));
    assert_eq!((r.status, r.code().as_str()), (422, "inputs.option_not_offered"), "{}", r.body);
    assert_eq!(ok(get(s.port, &path, &user))["approval"]["answers"], json!([]), "a refusal writes nothing");
    let mut stream = Stream::open(s.port, &user).ok().unwrap();
    stream.next();
    drain(&mut stream, Duration::from_millis(1500));
    let got = ok(post(s.port, &answer, &user, &json!({"option": "accept"})));
    let answers = got["approval"]["answers"].as_array().unwrap();
    assert_eq!((answers.len(), answers[0]["id"].clone(), answers[0]["option"].clone()), (1, got["answer"].clone(), json!("accept")), "{got}");
    assert!(answers[0]["delivery"]["state"].is_string(), "{got}");
    let kinds: BTreeSet<String> = drain(&mut stream, Duration::from_millis(1500)).iter().flat_map(|n| n["kinds"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect::<Vec<_>>()).collect();
    assert!(kinds.contains("inputs") && kinds.contains("deliveries"), "{kinds:?}");
}

/// What the acceptance rounds of the sidecar read an approval's end by, over a real answer: the
/// page of a channel carries the approval beside its messages, and the reader finds it there.
#[test]
fn the_acceptance_reader_finds_an_approval_in_a_page_as_it_is_served() {
    #[allow(dead_code)]
    #[path = "../../workriver-sidecar/tests/accept/path_verdict.rs"]
    mod reader;
    let (fx, s, user) = serve_fx(Fx::with(|w, _, worker| w.n.ask(&worker.0.id, 1)));
    let (id, card) = the_request(&fx);
    let place: String = store(&fx).query_row("SELECT intent_id FROM message WHERE id = ?1", [&card], |r| r.get(0)).unwrap();
    let got = ok(post(s.port, &format!("/api/approvals/{id}/answer"), &user, &json!({"option": "accept"})));
    let answer = got["answer"].as_str().unwrap().to_string();
    let read = |receipt: &str| {
        let mut page = ok(get(s.port, &format!("/api/chat?place=intent:{place}&limit=200"), &user));
        reader::approval_receipts(&reader::messages_of(&mut page).unwrap(), &[(id.clone(), receipt.to_string())].into())
    };
    assert_eq!(read(&answer).unwrap_err(), "INVALID approval answer or delivery", "not delivered yet");
    // No sidecar runs here to say that it took effect: the rows say it.
    let raw = store(&fx);
    assert_eq!(raw.execute("UPDATE delivery SET state = 'effect' WHERE thing_id = ?1", [&answer]).unwrap(), 1);
    assert_eq!(raw.execute("UPDATE approval SET state = 'settled', settled_how = 'answered' WHERE id = ?1", [&id]).unwrap(), 1);
    assert_eq!(read(&answer), Ok(()));
    assert!(read("another").is_err());
}

/// Each answer of a request says section 9's words (page.md 8.3: "every answer written is
/// listed, oldest first, each with its state line"), by the one function a message's delivery
/// has; it is R24's part, the user's alone: absent, not empty, for whoever else reads the
/// request (21.2 rule 1), on every route that carries the request.
#[test]
fn an_approval_s_answers_say_their_words_to_the_user_alone() {
    let (fx, s, user) = serve_fx(Fx::with(|w, _, worker| w.n.ask(&worker.0.id, 1)));
    let (id, card) = the_request(&fx);
    let got = ok(post(s.port, &format!("/api/approvals/{id}/answer"), &user, &json!({"option": "accept"})));
    let said = &got["approval"]["answers"][0]["said"];
    assert_eq!((said["kind"].clone(), said["word"].clone(), said["reason"].clone()), (json!("answer"), json!("not_delivered"), Value::Null), "{got}");
    assert_eq!(said["agent"], json!(fx.worker_id.as_str()), "{got}");
    assert!(said["since"].is_string() && said.get("take_back") == Some(&Value::Null), "{got}");
    let path = format!("/api/approvals/{id}");
    let mine = ok(get(s.port, &path, &user))["approval"].clone();
    assert_eq!(mine["answers"][0]["said"], *said);
    let needs = ok(get(s.port, "/api/needs", &user));
    let mut alone = mine.clone();
    alone.as_object_mut().unwrap().remove("answers");
    assert_eq!(needs["approvals"][0]["approval"], alone, "needs you: the same request, without its answers, which its row does not draw");
    assert_eq!(ok(get(s.port, &format!("/api/messages/{card}"), &user))["records"]["approvals"][&id], mine, "the card");
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("the worker that raised it", &fx.worker)] {
        let theirs = ok(get(s.port, &path, token))["approval"].clone();
        let answer = &theirs["answers"][0];
        assert!(answer.get("said").is_none() && answer["delivery"]["state"] == json!("waiting"), "{who}: {theirs}");
        let on_card = ok(get(s.port, &format!("/api/messages/{card}"), token))["records"]["approvals"][&id].clone();
        assert_eq!(on_card, theirs, "{who}: the card");
    }
}

// --- a gate's answer (W26, R24) ---

#[test]
fn a_gate_is_answered_by_the_user_alone_with_its_receipt_and_its_answers_are_the_user_s_to_read() {
    let (fx, s, user) = serve_fx(Fx::new());
    let answer = format!("/api/tasks/{}/answer", fx.gate.as_str());
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("a worker", &fx.worker)] {
        let r = post(s.port, &answer, token, &json!({"result": "done"}));
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("W26")), "{who}: {}", r.body);
    }
    for body in [json!({}), json!({"result": "problem"}), json!({"result": "maybe"}), json!({"result": "pass"}), json!({"result": "problem", "text": "why", "more": 1})] {
        assert_eq!(post(s.port, &answer, &user, &body).code(), "http.bad_body", "{body}");
    }
    let r = post(s.port, &answer, &user, &json!({"result": "problem", "text": "  "}));
    assert_eq!((r.status, r.code().as_str()), (422, "inputs.problem_without_text"), "{}", r.body);
    let task = format!("/api/tasks/{}", fx.gate.as_str());
    assert_eq!(ok(get(s.port, &task, &user))["task"]["answers"], json!([]), "nothing written by a refusal");
    let mut stream = Stream::open(s.port, &user).ok().unwrap();
    stream.next();
    drain(&mut stream, Duration::from_millis(1500));
    let got = ok(post(s.port, &answer, &user, &json!({"result": "problem", "text": "the page is blank"})));
    assert_eq!((got["answer"]["progress"].clone(), got["answer"]["reason"].clone(), got["answer"]["result"].clone()), (json!("confirmed"), Value::Null, json!("problem")), "{got}");
    assert_eq!((got["task"]["state"].clone(), got["task"]["answers"][0]["id"].clone()), (json!("answered"), got["answer"]["id"].clone()), "{got}");
    let kinds: BTreeSet<String> = drain(&mut stream, Duration::from_millis(1500)).iter().flat_map(|n| n["kinds"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect::<Vec<_>>()).collect();
    assert!(kinds.contains("inputs"), "{kinds:?}");
    // A second answer is a receipt too: not accepted, the gate's answer the first.
    let again = ok(post(s.port, &answer, &user, &json!({"result": "done"})));
    assert_eq!((again["answer"]["progress"].clone(), again["answer"]["reason"].clone()), (json!("not_accepted"), json!("already_answered")), "{again}");
    let whole = ok(get(s.port, &task, &user));
    assert_eq!(whole["task"]["answers"].as_array().unwrap().len(), 2);
    // R24: the task's own read has them, for the user alone; its card on one message, a batch and
    // its thread's page has them for nobody.
    let card: String = store(&fx).query_row("SELECT id FROM message WHERE record_kind = 'gate' AND record_id = ?1 AND text = 'A gate waits for you.'", [fx.gate.as_str()], |r| r.get(0)).unwrap();
    let (place, root): (String, String) = store(&fx).query_row("SELECT intent_id, thread_root FROM message WHERE id = ?1", [&card], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let shown = |token: &str| {
        let one = ok(get(s.port, &format!("/api/messages/{card}"), token))["records"]["tasks"][fx.gate.as_str()].clone();
        let batch = ok(get(s.port, &format!("/api/messages?ids={card}"), token))["records"]["tasks"][fx.gate.as_str()].clone();
        let page = ok(get(s.port, &format!("/api/chat?place=intent:{place}&root={root}"), token));
        let on_page = page["messages"].as_array().unwrap().iter().find(|m| m["id"] == json!(card)).map(|m| page["records"]["tasks"][m["record"]["id"].as_str().unwrap()].clone()).expect("the card on its thread's page");
        let t = ok(get(s.port, &task, token))["task"].clone();
        [t, one, batch, on_page]
    };
    let [own, cards @ ..] = shown(&user);
    assert_eq!(own["answers"], whole["task"]["answers"]);
    for t in cards {
        assert_eq!((t["id"].clone(), t.get("answers")), (json!(fx.gate.as_str()), None));
    }
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("a worker", &fx.worker)] {
        for t in shown(token) {
            assert_eq!((t["id"].clone(), t.get("answers")), (json!(fx.gate.as_str()), None), "{who}: the task without its answers");
        }
    }
}

// --- the post and the take-back (W22, W23, T18, T19, W25) ---

/// page.md 15 item 6: the page draws its own message from the draft at send and replaces it
/// by the written row by its draft id, also from a read that comes before the post's answer.
/// Two posts of the same text under two drafts in one channel are told apart by the read.
#[test]
fn a_read_names_each_posted_message_s_draft() {
    let (fx, s, user) = serve_fx(Fx::new());
    let i = fx.team.intent.as_str();
    let drafts = [workriver::ids::DraftId::new(), workriver::ids::DraftId::new()];
    let ids: Vec<Value> = drafts
        .iter()
        .map(|d| ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "text": "the same", "draft": d.as_str()})))["message"]["id"].clone())
        .collect();
    assert_ne!(ids[0], ids[1]);
    let page = ok(get(s.port, &format!("/api/chat?place=intent:{i}"), &user));
    for (d, id) in drafts.iter().zip(&ids) {
        let m = page["messages"].as_array().unwrap().iter().find(|m| m["id"] == *id).unwrap_or_else(|| panic!("{id} in {page}"));
        assert_eq!(m["draft"], json!(d.as_str()), "{m}");
    }
}

#[test]
fn a_post_is_written_once_per_draft_under_each_caller_s_row_and_taken_back_by_the_user_alone() {
    let (fx, s, user) = serve_fx(Fx::new());
    let i = fx.team.intent.as_str();
    let draft = workriver::ids::DraftId::new();
    let body = json!({"place": format!("intent:{i}"), "text": "from the page", "draft": draft.as_str()});
    let first = ok(post(s.port, "/api/chat/post", &user, &body));
    let id = first["message"]["id"].clone();
    assert_eq!((first["message"]["recipient"].clone(), first["message"]["text"].clone()), (json!("teamlead"), json!("from the page")), "{first}");
    // The first answer lost: the same draft again is the same message, and nothing more.
    let again = ok(post(s.port, "/api/chat/post", &user, &body));
    assert_eq!(again["message"]["id"], id);
    let count = |text: &str| store(&fx).query_row("SELECT count(*) FROM message WHERE text = ?1", [text], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("from the page"), 1);
    // Each under its row; out of scope refused with it.
    let to_lead = |text: &str| json!({"place": format!("intent:{i}"), "to": "teamlead", "text": text});
    ok(post(s.port, "/api/chat/post", &fx.manager, &to_lead("the manager's")));
    ok(post(s.port, "/api/chat/post", &fx.worker, &to_lead("a worker's")));
    for (who, token, row) in [("another intent's worker", &fx.other_worker, "T18"), ("a blind worker in the channel", &fx.blind, "T19")] {
        let r = post(s.port, "/api/chat/post", token, &to_lead("not mine"));
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{who}: {}", r.body);
    }
    assert_eq!(count("not mine"), 0);
    for bad in [json!({"place": format!("intent:{i}"), "text": "x", "to": "somebody"}), json!({"place": format!("intent:{i}"), "text": "x", "draft": "d1"}), json!({"place": format!("intent:{i}"), "text": "x", "more": 1})] {
        let r = post(s.port, "/api/chat/post", &user, &bad);
        assert!(r.status == 400 || r.status == 422, "{bad}: {}", r.body);
    }
    // W25: the user's own message alone.
    let back = format!("/api/messages/{}/take-back", id.as_str().unwrap());
    let r = post(s.port, &back, &fx.manager, &json!({}));
    assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("W25")), "{}", r.body);
    let got = ok(post(s.port, &back, &user, &json!({})));
    assert_eq!(got["message"]["id"], id);
    let void: bool = store(&fx).query_row("SELECT void_at IS NOT NULL FROM message WHERE id = ?1", [id.as_str().unwrap()], |r| r.get(0)).unwrap();
    assert!(void);
}

/// What an agent asks and does not wait for, over the API: Codex's card and one of `--ask`. Each is
/// a row of "needs you" and one of the numbers until it is answered or settled, read or not; its
/// card says how it stands; it takes one answer, the same again is that one, and every other is
/// told what stands. The asker settles its own.
#[test]
fn a_question_not_waited_for_waits_until_it_is_answered_or_settled() {
    let body = r#"{"item":"q","text":"Which colour?\n- red\n- blue","questions":[{"title":"Which colour?","options":["red","blue"]},{"title":"How many?"}]}"#;
    let (fx, s, user) = serve_fx(Fx::with(|w, _, (worker, _)| {
        let row = workriver::agents::question::Row { seq: 1, at: "2026-12-28T14:02:00.000Z", body };
        workriver::agents::question::cards(w.n.b, w.n.chat, &worker.id, "0123456789abcdef0123456789abcdef", 1, std::iter::once(row)).unwrap();
    }));
    let (p, i, a) = (fx.w.project.as_str(), fx.team.intent.as_str(), fx.worker_id.as_str());
    let place = format!("intent:{i}");
    let card = |token: &str, id: &str| {
        let page = ok(get(s.port, &format!("/api/chat?place={place}"), token));
        page["messages"].as_array().unwrap().iter().find(|m| m["id"] == json!(id)).unwrap_or_else(|| panic!("no card in {page}")).clone()
    };
    let needs = || ok(get(s.port, "/api/needs", &user))["questions"].clone();
    let counted = || ok(get(s.port, &format!("/api/projects/{p}/sidebar"), &user))["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(i)).unwrap()["needs"].as_u64().unwrap();
    let refused = |r: Answer, code: &str| assert_eq!((r.status, r.json()["refused"]["code"].clone()), (422, json!(code)), "{}", r.body);

    let row = needs()[0].clone();
    let id = row["message"].as_str().unwrap();
    let name = ok(get(s.port, &format!("/api/agents/{a}"), &user))["agent"]["name"].clone();
    let title = ok(get(s.port, &format!("/api/intents/{i}"), &user))["intent"]["title"].clone();
    let one = card(&user, id);
    assert_eq!(row, json!({"message": id, "agent": a, "agent_name": name, "role": "worker", "task": row["task"], "intent": {"id": i, "title": title}, "project": p, "title": "Which colour?", "more": 1, "since": one["created_at"]}));
    let asked = json!({"questions": [{"title": "Which colour?", "options": ["red", "blue"]}, {"title": "How many?"}], "at": "2026-12-28T14:02:00.000Z"});
    assert_eq!(one["record"], json!({"kind": "question", "id": a, "question": {"questions": asked["questions"], "at": asked["at"], "state": "open", "opening": 1}}));
    assert_eq!((one["author"].clone(), one["recipient"].clone()), (json!({"kind": "agent", "agent": a}), Value::Null));
    assert!(walk(&s, "/api/unread", &user, 200).iter().all(|m| m["id"] != json!(id)));
    let before = counted();
    ok(post(s.port, "/api/chat/read", &user, &json!({"place": place, "upto": one["pos"]})));
    assert_eq!(counted(), before, "read, and not answered");

    let answer = |id: &str, draft: &str, text: &str| post(s.port, "/api/chat/post", &user, &json!({"place": place, "root": id, "to": format!("agent:{a}"), "text": text, "draft": draft}));
    let first = ok(answer(id, id, "red"))["message"].clone();
    assert_eq!(ok(answer(id, id, "red"))["message"]["id"], first["id"]);
    refused(answer(id, id, "blue"), "inputs.question_answered");
    refused(answer(id, &format!("{id}:2"), "red"), "inputs.question_answered");
    assert_eq!((needs(), counted()), (json!([]), before - 1));
    let of_user = card(&user, id)["record"]["question"].clone();
    assert_eq!((of_user["state"].clone(), of_user["answer"]["id"].clone(), of_user["answer"]["text"].clone()), (json!("answered"), first["id"].clone(), json!("red")));
    assert!(of_user["answer"]["delivery"]["word"].is_string(), "{of_user}");
    assert_eq!(ok(get(s.port, &format!("/api/messages/{id}"), &user))["message"]["record"]["question"]["answer"]["id"], first["id"]);
    // An agent of the intent reads both, and nothing of the delivery (R24).
    let of_worker = card(&fx.worker, id)["record"]["question"].clone();
    assert_eq!(of_worker["answer"]["text"], of_user["answer"]["text"]);
    assert!(of_worker["answer"].get("delivery").is_none(), "{of_worker}");

    let ask = |token: &str, body: Value| post(s.port, "/api/chat/post", token, &body);
    let whole = json!({"place": place, "text": "We sell in two.", "ask": {"title": "Which size?", "options": ["S", "L"]}});
    let asked = ok(ask(&fx.worker, whole.clone()))["message"].clone();
    let id = asked["id"].as_str().unwrap();
    assert_eq!((asked["text"].clone(), asked["record"]["question"]["state"].clone()), (json!("Which size?\n\nWe sell in two."), json!("open")));
    refused(ask(&fx.worker, whole.clone()), "inputs.question_open");
    for (token, row) in [(&fx.other_worker, "T18a"), (&fx.blind, "W23a,T18a"), (&user, "W23a,T18a")] {
        let r = ask(token, whole.clone());
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{}", r.body);
    }
    let settle = |token: &str, id: &str| post(s.port, &format!("/api/questions/{id}/settle"), token, &json!({}));
    for (token, row) in [(&fx.manager, "W23b"), (&user, "W23b,T18b")] {
        let r = settle(token, id);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{}", r.body);
    }
    for _ in 0..2 {
        let settled = ok(settle(&fx.worker, id))["message"].clone();
        assert_eq!((settled["id"].clone(), settled["record"]["question"]["state"].clone(), settled["record"]["question"].get("answer")), (json!(id), json!("settled"), None));
    }
    refused(answer(id, id, "L"), "inputs.question_settled");
    let id = ok(ask(&fx.worker, whole))["message"]["id"].as_str().unwrap().to_owned();
    store(&fx).execute("UPDATE intent SET state = 'done' WHERE id = ?1", [i]).unwrap();
    assert_eq!((needs(), card(&user, &id)["record"]["question"]["state"].clone()), (json!([]), json!("over")));
}

// --- the user's stop and close on T15's and T16's routes (W28, W29), and R24's part ---

#[test]
fn the_user_stops_and_closes_an_agent_on_the_teamlead_s_routes_and_reads_its_orders_alone() {
    let (fx, s, user) = serve_fx(Fx::new());
    let w = fx.worker_id.as_str();
    let one = format!("/api/agents/{w}");
    let g = ok(get(s.port, &one, &user))["agent"]["generation"].as_u64().unwrap();
    assert_eq!(ok(get(s.port, &one, &user))["agent"]["orders"], json!([]));
    ok(post(s.port, &format!("/api/agents/{w}/stop"), &user, &json!({"generation": g, "turn": 1})));
    let closed = ok(post(s.port, &format!("/api/agents/{w}/close"), &user, &json!({"generation": g})));
    assert_eq!(closed["closing"], json!("waits"), "{closed}");
    let orders = ok(get(s.port, &one, &user))["agent"]["orders"].clone();
    let kinds: Vec<&str> = orders.as_array().unwrap().iter().map(|o| o["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"close") && orders.as_array().unwrap().iter().all(|o| o["generation"] == json!(g)), "{orders}");
    // Each with section 9's word, the service's, by how far it is: the service carries out the
    // close by itself, so it may be over by now.
    let close = orders.as_array().unwrap().iter().find(|o| o["kind"] == json!("close")).unwrap();
    let word = match close["state"].as_str().unwrap() { "waiting" => "not_delivered", "begun" => "in_progress", "effect" => "took_effect", other => panic!("{other}: {orders}") };
    assert_eq!(close["word"], json!(word), "{orders}");
    assert!(orders.as_array().unwrap().iter().all(|o| o["word"].is_string()), "{orders}");
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead)] {
        let a = ok(get(s.port, &one, token));
        assert!(a["agent"].get("orders").is_none(), "{who}: {a}");
        for state in ["live", "closed"] {
            let list = ok(get(s.port, &format!("/api/agents?project={}&intent={}&state={state}", fx.w.project.as_str(), fx.team.intent.as_str()), token));
            assert!(list["items"].as_array().unwrap().iter().all(|a| a.get("orders").is_none()), "{who}");
        }
    }
    let listed = || ["live", "closed"]
        .iter()
        .flat_map(|state| ok(get(s.port, &format!("/api/agents?project={}&intent={}&state={state}", fx.w.project.as_str(), fx.team.intent.as_str()), &user))["items"].as_array().unwrap().clone())
        .find(|a| a["id"] == json!(w))
        .map(|a| a["orders"].clone());
    // Compared where nothing changed around the list's read: the same alone before it and after.
    let alone = || ok(get(s.port, &one, &user))["agent"]["orders"].clone();
    let (mine, same) = (0..50)
        .find_map(|_| {
            let (before, mine) = (alone(), listed());
            (before == alone()).then_some((mine, before))
        })
        .expect("the orders come to rest");
    assert_eq!(mine, Some(same), "the list carries the same part");
}

// --- a sweep (W30) and one input with its state (R24) ---

fn entry_json(agent: &str, pid: u32) -> Value {
    json!({"machine": node::A, "pid": pid, "start": 1_700_000_000u64, "boot": "boot-1", "found": {"marker": format!("WORKRIVER_AGENT=x-{pid}")}, "agent": agent, "sidecar": false, "fence": 1, "command": "codex", "listed": "leftover"})
}

#[test]
fn a_sweep_is_the_user_s_alone_names_its_processes_whole_and_each_input_is_read_with_its_state_by_the_user_alone() {
    let (fx, s, user) = serve_fx(Fx::new());
    let w = fx.worker_id.as_str();
    let machine = fx.w.here.me.as_str().to_string();
    let path = format!("/api/machines/{machine}/sweep");
    let one = entry_json(w, 4242);
    let by_record = json!({"machine": machine, "pid": 4243, "start": 1_700_000_001u64, "boot": "boot-1", "found": "record", "agent": w, "sidecar": false, "fence": 1, "command": "codex", "listed": "harness_left"});
    let body = json!({"processes": [one, by_record]});
    refused_but(&fx, &s, &user, &path, &body, &["the user"], "W30");
    let rows = || store(&fx).query_row("SELECT count(*) FROM sweep", [], |r| r.get::<_, i64>(0)).unwrap();
    // Refused before anything is written: no process, an entry not as the list gave it, no such machine.
    let r = post(s.port, &path, &user, &json!({"processes": []}));
    assert_eq!((r.status, r.code().as_str()), (422, "inputs.sweep_names_none"), "{}", r.body);
    let mut partial = one.clone();
    partial.as_object_mut().unwrap().remove("fence");
    for bad in [json!({"processes": [partial]}), json!({"processes": [{"pid": 1}]}), json!({"processes": [entry_json("not an id", 1)]})] {
        assert_eq!(post(s.port, &path, &user, &bad).code(), "http.bad_entry", "{bad}");
    }
    assert_eq!(post(s.port, &path, &user, &json!({"processes": [one], "all": true})).code(), "http.bad_body");
    let r = post(s.port, &format!("/api/machines/{}/sweep", "0193a000-0000-7000-8000-0000000000ff"), &user, &body);
    assert_eq!(r.status, 404, "{}", r.body);
    assert_eq!(rows(), 0, "nothing written by a refusal");
    let got = ok(post(s.port, &path, &user, &body));
    let sweep = &got["sweep"];
    assert_eq!((sweep["progress"].clone(), sweep["report"].clone(), sweep["machine"].clone(), sweep["processes"].clone()), (json!("accepted"), Value::Null, json!(machine), body["processes"].clone()), "{got}");
    assert_eq!(sweep["word"], json!("in_progress"), "accepted: section 9's words");
    assert_eq!(rows(), 1);
    // R24: one input with its state, a sweep's receipt, a gate answer's, a stop's delivery.
    let sid = sweep["id"].as_str().unwrap();
    let input = ok(get(s.port, &format!("/api/inputs/{sid}"), &user));
    assert_eq!((input["input"]["kind"].clone(), input["input"]["sweep"]["id"].clone()), (json!("sweep"), json!(sid)), "{input}");
    let gate = ok(post(s.port, &format!("/api/tasks/{}/answer", fx.gate.as_str()), &user, &json!({"result": "done"})));
    let gid = gate["answer"]["id"].as_str().unwrap();
    let input = ok(get(s.port, &format!("/api/inputs/{gid}"), &user));
    assert_eq!((input["input"]["kind"].clone(), input["input"]["gate_answer"]["progress"].clone()), (json!("gate_answer"), json!("confirmed")), "{input}");
    assert_eq!(input["input"]["gate_answer"]["word"], json!("took_effect"), "confirmed: section 9's words");
    let g = ok(get(s.port, &format!("/api/agents/{w}"), &user))["agent"]["generation"].clone();
    let stopping = ok(post(s.port, &format!("/api/agents/{w}/stop"), &user, &json!({"generation": g, "turn": 1})));
    let thing = stopping["stopping"]["waits"].as_str().unwrap().strip_prefix("order:").unwrap().to_string();
    let input = ok(get(s.port, &format!("/api/inputs/{thing}"), &user));
    assert_eq!((input["input"]["kind"].clone(), input["input"]["id"].clone()), (json!("stop"), json!(thing)), "{input}");
    assert!(input["input"]["state"].is_string(), "{input}");
    for (who, token) in everyone(&fx, &user).into_iter().filter(|(who, _)| *who != "the user") {
        let r = get(s.port, &format!("/api/inputs/{sid}"), token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("R24")), "{who}: {}", r.body);
    }
    let r = get(s.port, &format!("/api/inputs/{}", workriver::ids::InputId::new()), &user);
    assert_eq!((r.status, r.code().as_str()), (404, "inputs.no_input"), "{}", r.body);
}

// --- names, needs-you and the counts (page.md 3.4, 7.2, 4) ---

/// What [`with_names`] wrote: a message of the first team's teamlead whose text holds every
/// kind of id, and the ids.
struct Named {
    task: TaskId,
    draft: IntentId,
    old: IntentId,
    new: IntentId,
    /// An intent of another project, with that project.
    elsewhere: (ProjectId, IntentId),
    missing: IntentId,
}

/// [`Fx`] with a draft intent, an intent superseded by a later attempt, a task of the first
/// team, and a message in the first intent's channel naming them, the manager, the first
/// intent and an id of nothing: as references, bare and in code.
fn with_names() -> (Fx, Named) {
    let got = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, _| {
        let task = w.task(team, Kind::Research, None);
        let draft = w.intent("a draft");
        let old = w.intent("first attempt");
        let new = w.work().supersede(&w.mc, &old, &new_intent("second attempt"), None).unwrap();
        let other = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "other".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
        let there = w.work().add_intent(&w.user, &other, &new_intent("in the other")).unwrap();
        let missing = IntentId::new();
        let text = format!(
            "see <#task:{}>, {} and `{}`; ask <@agent:{}>; the old {}, {} and {}.",
            task.as_str(),
            team.intent.as_str(),
            draft.as_str(),
            w.manager.id.as_str(),
            old.as_str(),
            there.as_str(),
            missing.as_str()
        );
        w.n.b
            .write(|u| -> Result<(), workriver::access::Error> {
                let v = <workriver::store::Sqlite as Backend>::view(u);
                let scope = workriver::access::chat::scope(&team.tl.principal(v)?)?;
                let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
                w.n.chat.post_quiet(u, &scope, place, &text, workriver_chat::Quiet::Human, None, None)?;
                Ok(())
            })
            .unwrap();
        *got.borrow_mut() = Some(Named { task, draft, old, new, elsewhere: (other, there), missing });
    });
    let named = got.into_inner().unwrap();
    (fx, named)
}

/// The names map of the page of the first intent's channel that holds the message naming
/// `n.task`, as `token` reads it.
fn names_as(s: &Serve, fx: &Fx, n: &Named, token: &str) -> Value {
    let page = ok(get(s.port, &format!("/api/chat?place=intent:{}&limit=200", fx.team.intent.as_str()), token));
    assert!(page["messages"].as_array().unwrap().iter().any(|m| m["text"].as_str().unwrap().contains(n.task.as_str())), "{page}");
    page["names"].clone()
}

fn intent_no(s: &Serve, user: &str, i: &IntentId) -> i64 {
    ok(get(s.port, &format!("/api/intents/{}", i.as_str()), user))["intent"]["no"].as_i64().unwrap()
}

/// Every id in a page's texts is named through the reader's own rows (R4, R7, R12), with one
/// map for the page; what the reader may not read is "not here", as an id of nothing is.
#[test]
fn a_pages_ids_are_named_as_its_reader_may_read_them() {
    let (fx, n) = with_names();
    let (fx, s, user) = serve_fx(fx);
    let first = intent_no(&s, &user, &fx.team.intent);
    let task_no = ok(get(s.port, &format!("/api/tasks/{}", n.task.as_str()), &user))["task"]["no"].as_i64().unwrap();
    let (draft_no, old_no) = (intent_no(&s, &user, &n.draft), intent_no(&s, &user, &n.old));
    let manager = ok(get(s.port, &format!("/api/agents/{}", fx.w.manager.id.as_str()), &user))["agent"]["name"].clone();
    let not_here = json!({"kind": "not_here"});

    let mine = names_as(&s, &fx, &n, &user);
    assert_eq!(mine[n.task.as_str()], json!({"kind": "task", "name": format!("i{first}#{task_no}"), "title": "a task", "project": fx.w.project.as_str(), "intent": fx.team.intent.as_str(), "earlier": false}), "{mine}");
    assert_eq!(mine[fx.team.intent.as_str()]["name"], json!(format!("i{first}")));
    assert_eq!(mine[n.draft.as_str()], json!({"kind": "intent", "name": format!("i{draft_no}"), "title": "a draft", "project": fx.w.project.as_str(), "earlier": false}));
    assert_eq!(mine[n.old.as_str()], json!({"kind": "intent", "name": format!("i{old_no}"), "title": "first attempt", "project": fx.w.project.as_str(), "earlier": true}), "a later attempt supersedes it");
    assert_eq!(mine[fx.w.manager.id.as_str()], json!({"kind": "agent", "name": manager}));
    assert_eq!(mine[n.elsewhere.1.as_str()]["project"], json!(n.elsewhere.0.as_str()), "its own project, not the page's");
    assert_eq!(mine[n.missing.as_str()], not_here);

    // A worker of the intent: its intent and task; the others' rows are not its own.
    let worker = names_as(&s, &fx, &n, &fx.worker);
    assert_eq!(worker[n.task.as_str()], mine[n.task.as_str()]);
    assert_eq!(worker[fx.team.intent.as_str()], mine[fx.team.intent.as_str()]);
    for id in [n.draft.as_str(), n.old.as_str(), n.elsewhere.1.as_str(), fx.w.manager.id.as_str(), n.missing.as_str()] {
        assert_eq!(worker[id], not_here, "{id}: {worker}");
    }
    assert_eq!(keys(&worker), keys(&mine), "the same ids, whoever reads");

    // A blind worker gets no map (R8): the ids as written.
    let blind = fx.w.n.b.read(|v| views::names::of_texts(fx.w.n.b, v, &fx.blind_caller, [format!("{}", fx.team.intent.as_str()).as_str()])).unwrap();
    assert!(blind.is_none());
}

/// What [`with_a_fix`] wrote: a finding of the first team's review, the fix it caused, and
/// the ids the fix's note names besides.
struct Fix {
    review: TaskId,
    finding: FindingId,
    fix: TaskId,
    /// A blind review the same finding caused, and its reviewer.
    blind: TaskId,
    blind_caller: Calling,
    /// The second intent's task, whose row the first team's worker may not read.
    elsewhere: TaskId,
    missing: IntentId,
}

/// [`Fx`] with a fix caused by an accepted finding, a note and evidence on it, and a blind
/// review of the same cause.
fn with_a_fix() -> (Fx, Fix) {
    let got = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, _| {
        let (reviewer, rc) = w.worker(team, &model("claude", None));
        let review = w.task(team, Kind::Review, None);
        let _ = w.work().assign(&team.tl, &review, &reviewer.id).unwrap();
        let _ = w.work().start_task(&rc, &review).unwrap();
        // Numbered 1 to 4 in the order given; each named by its place within its level.
        let findings = [(Level::P1, "it breaks"), (Level::P2, "slow"), (Level::P1, "it breaks again"), (Level::P2, "unclear")].map(|(level, text)| finding(level, text));
        let found = w.work().deliver(&rc, &review, &Delivery { findings: findings.into(), reviewed_sha: Some(sha("abc123")), ..note("four problems") }).unwrap();
        w.work().decide(&team.tl, &found[0], FindingState::Accepted, Some("right")).unwrap();
        let caused = |kind, blind| w.work().add_task(&team.tl, &team.intent, &NewTask { causes: vec![found[0].clone()], blind, ..w.new_task(&team, kind, "after the finding") }).unwrap();
        let fix = caused(Kind::Implement, false);
        let blind = caused(Kind::Review, true);
        let (_, blind_caller) = w.blind_worker(team, &blind, &model("claude", None));
        let other = w.team("elsewhere");
        let elsewhere = w.task(&other, Kind::Research, None);
        let missing = IntentId::new();
        w.work().add_note(&team.tl, &fix, &format!("as <#task:{}> and {} do, not {}", review.as_str(), elsewhere.as_str(), missing.as_str())).unwrap();
        w.work().add_evidence(&team.tl, &fix, "cargo test", "12 passed", None).unwrap();
        *got.borrow_mut() = Some(Fix { review, finding: found[0].clone(), fix, blind, blind_caller, elsewhere, missing });
    });
    let fix = got.into_inner().unwrap();
    (fx, fix)
}

#[test]
fn the_flow_names_each_task_that_found_a_cause_once() {
    let (fx, n) = with_a_fix();
    let (fx, s, user) = serve_fx(fx);
    let path = format!("/api/intents/{}/tasks", fx.team.intent);
    let tl = &fx.teamlead;
    let review = fx.blind_task.as_str();
    ok(post(s.port, &format!("/api/tasks/{review}/start"), &fx.blind, &json!({})));
    let finding = |text: &str| json!({"level": "p2", "text": text, "impact": "i", "places": ["a.rs"]});
    let delivered = ok(post(s.port, &format!("/api/tasks/{review}/deliver"), &fx.blind, &json!({
        "note": "seen", "findings": [finding("one problem"), finding("another problem")], "reviewed_sha": sha("a1")
    })));
    let made = delivered["findings_made"].as_array().unwrap();
    for f in made {
        ok(post(s.port, &format!("/api/findings/{}/decide", f.as_str().unwrap()), tl, &json!({"decision": "accepted", "note": "right"})));
    }
    let fix = |causes: Value| ok(post(s.port, &path, tl, &json!({"kind": "design", "title": "fix", "text": "t", "line": fx.line, "causes": causes})))["task"]["id"].as_str().unwrap().to_owned();
    let one = fix(json!(made));
    let both = fix(json!([made[0], n.finding, made[1]]));
    let rows = whole(&s, &path, &user);
    let row = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap();
    assert!(row(review).get("finding_sources").is_none());
    assert_eq!(row(&one)["finding_sources"], json!([review]));
    assert_eq!(row(&both)["finding_sources"], json!([review, n.review]));
    assert_eq!(row(&both)["after"], json!([]));
    assert!(task_row(&s, &user, &both).get("finding_sources").is_none());
    assert_eq!(row(n.blind.as_str())["finding_sources"], json!([n.review]));
    let agent = AgentId::parse(row(n.blind.as_str())["agent"].as_str().unwrap()).unwrap();
    let blind = settled(&s, &user, &agent, fx.w.n.row_of(&agent).generation);
    let mine = whole(&s, &path, &blind);
    assert_eq!(ids(&mine), [n.blind.as_str()]);
    assert!(mine[0].get("finding_sources").is_none());
}

#[test]
fn the_flow_names_each_source_of_current_inputs_and_revisions_once() {
    let (fx, s, user) = served();
    let list = format!("/api/intents/{}/tasks", fx.team.intent);
    let add = |kind: &str, fields: Value| {
        let mut body = json!({"kind": kind, "title": "task", "text": "work", "line": fx.line});
        body.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        ok(post(s.port, &list, &fx.teamlead, &body))["task"]["id"].as_str().unwrap().to_owned()
    };
    let edit = |id: &str, fields: Value| ok(post(s.port, &format!("/api/tasks/{id}/edit"), &fx.teamlead, &fields));
    let design = add("design", json!({}));
    ok(post(s.port, &format!("/api/tasks/{design}/start"), &fx.teamlead, &json!({})));
    ok(post(s.port, &format!("/api/tasks/{design}/deliver"), &fx.teamlead,
        &json!({"note":"detailed design","title":"design","more":[{"text":"requirements","title":"requirements"}]})));
    let outputs = whole(&s, &format!("/api/intents/{}/outputs?task={design}", fx.team.intent), &user);
    let (first, second) = (&outputs[0]["id"], &outputs[1]["id"]);
    ok(post(s.port, &format!("/api/tasks/{}/answer", fx.gate), &user, &json!({"result":"done"})));
    let answer = task_row(&s, &user, fx.gate.as_str())["output"]["id"].clone();
    let target = add("design", json!({"inputs":[first, answer],"revises":[second]}));
    let review = add("review", json!({"reviews":first}));
    edit(fx.blind_task.as_str(), json!({"inputs":[first]}));

    let rows = whole(&s, &list, &user);
    let row = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap();
    let sources = row(&target)["given_sources"].as_array().expect("the list names input and revision sources");
    assert_eq!(sources.len(), 2);
    assert!(sources.contains(&json!(design)) && sources.contains(&json!(fx.gate)), "{sources:?}");
    assert_eq!(row(&target)["after"], json!([]));
    assert!(row(&review).get("given_sources").is_none());
    assert_eq!(row(&review)["review_of"], design);
    assert_eq!(row(fx.blind_task.as_str())["given_sources"], json!([design]));
    let mine = whole(&s, &list, &fx.blind);
    assert_eq!(ids(&mine), [fx.blind_task.as_str()]);
    assert!(mine[0].get("given_sources").is_none());
    assert!(task_row(&s, &user, &target).get("given_sources").is_none());

    edit(&target, json!({"inputs":[]}));
    let target_row = || whole(&s, &list, &user).into_iter().find(|row| row["id"] == target).unwrap();
    assert_eq!(target_row()["given_sources"], json!([design]), "only the revision remains");
    edit(&target, json!({"revises":[]}));
    assert!(target_row().get("given_sources").is_none());
}

/// `tasks/{id}` gives what the task's panel draws besides the row: when each note was added,
/// the finding that caused it whole, and the names of the ids in its texts and of who wrote
/// them, each by the reader's own rows.
#[test]
fn a_tasks_own_read_names_its_ids_and_gives_its_cause_whole() {
    let (fx, n) = with_a_fix();
    let (fx, s, user) = serve_fx(fx);
    let path = format!("/api/tasks/{}", n.fix.as_str());
    let mine = ok(get(s.port, &path, &user));
    let task = &mine["task"];
    assert_eq!((&task["causes"], &task["cause_finding"]["id"]), (&json!([n.finding.as_str()]), &json!(n.finding.as_str())), "{mine}");
    assert_eq!((&task["cause_finding"]["text"], &task["cause_finding"]["decided_note"]), (&json!("it breaks"), &json!("right")));
    let note = &task["notes"][0];
    assert!(note["at"].as_str().is_some_and(|at| at.starts_with("20") && at.ends_with('Z')), "{note}");
    let names = &mine["names"];
    assert_eq!(names[note["by"].as_str().unwrap()]["kind"], json!("agent"), "who added the note: {names}");
    assert_eq!(names[n.elsewhere.as_str()]["kind"], json!("task"), "a task of another intent: {names}");
    assert_eq!(names[n.missing.as_str()], json!({"kind": "not_here"}));

    // A worker of the intent: the same ids; another intent's task is not here for it.
    let worker = ok(get(s.port, &path, &fx.worker));
    assert_eq!(keys(&worker["names"]), keys(names));
    assert_eq!(worker["names"][n.elsewhere.as_str()], json!({"kind": "not_here"}));
    assert_eq!(worker["task"]["cause_finding"], task["cause_finding"]);

    // A task no finding caused carries none.
    let plain = ok(get(s.port, &format!("/api/tasks/{}", fx.implement.as_str()), &user));
    assert!(plain["task"].get("cause_findings").is_none() && plain["task"].get("cause_finding").is_none(), "{plain}");
}

/// A finding of the largest texts with its additions is in the answer once, alone or with others:
/// a second copy of it would not fit what the command line takes (5 MiB).
#[test]
fn the_findings_that_caused_a_task_are_sent_once() {
    let (fx, s, user) = served();
    let (tl, b) = (&fx.teamlead, fx.blind_task.as_str());
    ok(post(s.port, &format!("/api/tasks/{b}/start"), &fx.blind, &json!({})));
    let long = |c: &str| c.repeat(900 * 1024);
    let found = |text: &str| json!({"level": "p1", "text": text, "impact": "i", "places": ["a.rs"]});
    let made = ok(post(s.port, &format!("/api/tasks/{b}/deliver"), &fx.blind, &json!({"note": "seen", "findings": [found(&long("x")), found("small")], "reviewed_sha": sha("a1")})));
    let made: Vec<&str> = made["findings_made"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    for c in ["y", "z"] {
        ok(post(s.port, &format!("/api/findings/{}/notes", made[0]), tl, &json!({"text": long(c)})));
    }
    for f in &made {
        ok(post(s.port, &format!("/api/findings/{f}/decide"), tl, &json!({"decision": "accepted", "note": "right"})));
    }
    let fix = |causes: &[&str]| ok(post(s.port, &format!("/api/intents/{}/tasks", fx.team.intent), tl, &json!({"kind": "implement", "title": "fix", "text": "t", "line": fx.line, "causes": causes})))["task"]["id"].as_str().unwrap().to_string();
    for (causes, whole, not) in [(&made[..1], "cause_finding", "cause_findings"), (&made[..], "cause_findings", "cause_finding")] {
        let read = get(s.port, &format!("/api/tasks/{}", fix(causes)), &user);
        assert_eq!(["x", "y", "z"].map(|c| read.body.matches(&long(c)).count()), [1, 1, 1], "{whole}");
        assert!(read.body.len() < 3 << 20, "{whole}: {} bytes", read.body.len());
        let task = ok(read)["task"].clone();
        assert!(!task[whole].is_null() && task.get(not).is_none(), "{whole}");
    }
}

/// A review's own read names each finding by its place within its level, and says every task
/// it led to, not the first alone; the finding that caused a task has the same name there.
#[test]
fn a_reviews_own_read_names_its_findings_and_says_what_each_led_to() {
    let (fx, n) = with_a_fix();
    let (_fx, s, user) = serve_fx(fx);
    let review = ok(get(s.port, &format!("/api/tasks/{}", n.review.as_str()), &user));
    let found = review["task"]["findings"].as_array().unwrap();
    assert_eq!(found.iter().map(|f| f["name"].as_str().unwrap()).collect::<Vec<_>>(), ["P1-1", "P2-1", "P1-2", "P2-2"], "{found:?}");
    assert_eq!(found[0]["leads_to"], json!([n.fix.as_str(), n.blind.as_str()]), "{found:?}");
    assert!(found[1..].iter().all(|f| f["leads_to"] == json!([])), "{found:?}");
    let fix = ok(get(s.port, &format!("/api/tasks/{}", n.fix.as_str()), &user));
    assert_eq!(fix["task"]["cause_finding"]["name"], json!("P1-1"));
}

/// A blind reviewer's read of its own task names nothing and shows no other review's finding:
/// the ids as written (R8).
#[test]
fn a_blind_reviewers_task_carries_no_names_and_no_cause() {
    let (fx, n) = with_a_fix();
    let b = fx.w.n.b;
    let (parts, names) = b.read(|v| views::task_alone(b, v, fx.w.n.others, fx.w.n.chat, &n.blind_caller, &n.blind)).unwrap();
    assert_eq!(parts.detail.task.causes, [n.finding.clone()]);
    assert!(parts.causes.is_empty() && parts.led_to.is_none() && names.is_none(), "{names:?}");
}

/// A typed name resolves to what it names now in the project: an intent's number to its
/// present attempt, a task's to that intent's task; what the reader may not read, or what is
/// not there, is "not here".
#[test]
fn a_typed_name_resolves_through_the_readers_rows() {
    let (fx, n) = with_names();
    let (fx, s, user) = serve_fx(fx);
    let p = fx.w.project.as_str();
    let first = intent_no(&s, &user, &fx.team.intent);
    let task_no = ok(get(s.port, &format!("/api/tasks/{}", n.task.as_str()), &user))["task"]["no"].as_i64().unwrap();
    let old_no = intent_no(&s, &user, &n.old);
    let names = format!("i{first},i{first}#{task_no},i{old_no},i999,i{first}#999");
    let path = format!("/api/names?project={p}&names={}", names.replace('#', "%23"));
    let items = whole(&s, &path, &user);
    assert_eq!(
        items,
        vec![
            json!({"name": format!("i{first}"), "kind": "intent", "id": fx.team.intent.as_str(), "title": "first"}),
            json!({"name": format!("i{first}#{task_no}"), "kind": "task", "id": n.task.as_str(), "title": "a task"}),
            json!({"name": format!("i{old_no}"), "kind": "intent", "id": n.new.as_str(), "title": "second attempt"}),
            json!({"name": "i999", "kind": "not_here"}),
            json!({"name": format!("i{first}#999"), "kind": "not_here"}),
        ]
    );
    let worker = whole(&s, &path, &fx.worker);
    assert_eq!(worker[..2], items[..2]);
    assert_eq!(worker[2], json!({"name": format!("i{old_no}"), "kind": "not_here"}), "not the worker's intent");
    for (bad, code) in [("i0", "http.bad_name"), ("x1", "http.bad_name")] {
        assert_eq!(get(s.port, &format!("/api/names?project={p}&names={bad}"), &user).code(), code, "{bad}");
    }
    assert_eq!(get(s.port, "/api/names?names=i1", &user).code(), "http.no_project");
}

/// [`Fx`] with messages to the user, and agents whose harness cannot be used: on this machine two
/// of `codex` whose sign-in expired at different times; and out of quota at different times, on
/// another, not connected, two of `codex` and one of `claude` with a message waiting, one with
/// none, and one closed; and on this one a `codex` with a message waiting, whose process the
/// service finds ended.
fn waiting_for_the_user() -> Fx {
    waiting_for_the_user_and(|_, _| ())
}

/// [`waiting_for_the_user`], with `extra` written to the records after it.
fn waiting_for_the_user_and(extra: impl FnOnce(&World, &Team)) -> Fx {
    Fx::with(|w, team, _| {
        let scope_post = |text: &str| {
            w.n.b
                .write(|u| -> Result<(), workriver::access::Error> {
                    let v = <workriver::store::Sqlite as Backend>::view(u);
                    let scope = workriver::access::chat::scope(&team.tl.principal(v)?)?;
                    let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
                    w.n.chat.post_quiet(u, &scope, place, text, workriver_chat::Quiet::Human, None, None)?;
                    Ok(())
                })
                .unwrap()
        };
        for k in 1..=3 {
            scope_post(&format!("for the user {k}"));
        }
        let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
        let (here, other) = (&w.n.me, &node::mid(node::B));
        for (machine, harness, reason, since, messages, state) in [
            (here, "codex", "sign_in", "2026-01-02T00:00:00Z", 0, "idle"),
            (here, "codex", "sign_in", "2026-01-01T00:00:00Z", 1, "idle"),
            (here, "codex", "quota", "2025-12-31T00:00:00Z", 1, "idle"),
            (other, "codex", "quota", "2025-12-30T00:00:00Z", 0, "idle"),
            (other, "codex", "quota", "2026-01-02T00:00:00Z", 2, "idle"),
            (other, "codex", "quota", "2026-01-01T00:00:00Z", 1, "idle"),
            (other, "codex", "quota", "2025-12-31T00:00:00Z", 1, "closed"),
            (other, "claude", "quota", "2025-12-31T00:00:00Z", 1, "idle"),
        ] {
            let a = w.n.put_agent(Role::Worker, &w.project, Some(&team.intent), machine, &model(harness, None));
            sent_to(w, &place, &a.id, messages);
            w.n.raw().execute("UPDATE agent SET unusable_reason = ?1, unusable_since = ?2, state = ?3 WHERE id = ?4", workriver::store::rusqlite::params![reason, since, state, a.id.as_str()]).unwrap();
        }
        extra(w, team);
    })
}

/// Closes the reviewer of `team`'s blind review, for a test that counts what needs the user. Of one
/// whose process only ended, the review stands still after 60 s and is counted too.
fn close_reviewer(w: &World, team: &Team) {
    let id: String = w.n.raw().query_row("SELECT agent_id FROM task WHERE blind AND intent_id = ?1", [team.intent.as_str()], |r| r.get(0)).unwrap();
    w.n.set_life(&AgentId::parse(&id).unwrap(), "closed", true);
}

/// The same thing failing inside the data service again and again is one line of "needs you",
/// with since when and the machine the service runs on (runtime.md 12.7). Here the pass cannot
/// make a gate wait: the store refuses it. The service goes on, what failed is not skipped,
/// and the line leaves once it is done.
#[test]
fn what_keeps_failing_inside_is_a_line_until_it_is_done() {
    let gate = std::cell::OnceCell::new();
    let fx = Fx::with(|w, team, _| {
        gate.set(w.task(team, Kind::Gate, None)).unwrap();
        w.n.raw().execute_batch("CREATE TRIGGER refused BEFORE UPDATE ON task WHEN NEW.state = 'waiting' BEGIN SELECT RAISE(ABORT, 'refused'); END").unwrap();
    });
    let gate = gate.into_inner().unwrap();
    let from = SystemTime::now();
    let (fx, s, user) = serve_fx(fx);
    let needs = || ok(get(s.port, "/api/needs", &user));
    let state = || ok(get(s.port, &format!("/api/tasks/{}", gate.as_str()), &user))["task"]["state"].clone();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < end, "{what}: {}\n{}", needs(), s.log());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    until("it failed three times", &|| needs()["failing"].is_object());
    let failing = needs()["failing"].clone();
    assert_eq!(failing["machine"], json!(fx.w.n.me.as_str()));
    let since = UNIX_EPOCH + Duration::from_millis(failing["since_ms"].as_u64().unwrap() + 1);
    assert!(from <= since && since <= SystemTime::now() + Duration::from_millis(1), "since the first failure: {failing}");
    let machines = ok(get(s.port, "/api/machines", &user));
    assert!(machines["items"].as_array().unwrap().iter().any(|m| m["id"] == failing["machine"]), "its card is there to open");
    assert_eq!(state(), json!("todo"));
    store(&fx).execute_batch("DROP TRIGGER refused").unwrap();
    until("the gate waits", &|| state() == json!("waiting"));
    until("the line left", &|| needs().get("failing").is_none());
}

/// "Needs you" is the user's: the gates waiting, whole; the unread messages' first page, the
/// rest by `GET /api/unread?after=`, with their authors' and their intents' names; one sign-in
/// row, and one quota row, per machine and harness.
#[test]
fn what_waits_for_the_user_is_read_in_one_answer() {
    let (fx, s, user) = serve_fx(waiting_for_the_user());
    let first = intent_no(&s, &user, &fx.team.intent);
    let gate_no = ok(get(s.port, &format!("/api/tasks/{}", fx.gate.as_str()), &user))["task"]["no"].as_i64().unwrap();
    let until = Instant::now() + Duration::from_secs(30);
    let needs = loop {
        let needs = ok(get(s.port, "/api/needs?limit=2", &user));
        // Until the service has found this machine's agent ended: it waits for no quota.
        if needs["quota"].as_array().unwrap().iter().all(|q| q["machine"] != json!(fx.w.n.me.as_str())) { break needs }
        assert!(Instant::now() < until, "{needs}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let gates = needs["gates"].as_array().unwrap();
    assert_eq!(gates.len(), 1, "{needs}");
    assert_eq!((gates[0]["task"].as_str(), gates[0]["name"].clone(), gates[0]["intent"].as_str(), gates[0]["project"].as_str()), (Some(fx.gate.as_str()), json!(format!("i{first}#{gate_no}")), Some(fx.team.intent.as_str()), Some(fx.w.project.as_str())));
    assert!(gates[0]["since"].is_string());
    // Its card: the gate's message where it waits, by the card's own id.
    let card = store(&fx).query_row("SELECT id FROM message WHERE record_kind = 'gate' AND record_id = ?1", [fx.gate.as_str()], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(gates[0]["card"].as_str(), Some(card.as_str()), "{needs}");
    // The messages: a page of the unread list over every place; going on is that list's.
    let page = &needs["messages"];
    let mut seen = page["items"].as_array().unwrap().clone();
    assert_eq!(seen.len(), 2);
    let next = page["next"].as_str().expect("more remains");
    seen.extend(walk(&s, &format!("/api/unread?after={next}"), &user, 200));
    assert_eq!(seen, walk(&s, "/api/unread", &user, 200));
    assert!(texts(&seen).iter().filter(|t| t.starts_with("for the user")).count() == 3);
    // An agent's message is named by its author too: the list is over several places, with no
    // conversation's agents to name it by.
    let whole = ok(get(s.port, "/api/needs", &user));
    let author = whole["messages"]["items"].as_array().unwrap().iter().find_map(|m| m["author"]["agent"].as_str()).expect("the teamlead wrote some").to_owned();
    let name = ok(get(s.port, &format!("/api/agents/{author}"), &user))["agent"]["name"].clone();
    assert_eq!(whole["messages"]["names"][&author], json!({"kind": "agent", "name": name}), "{whole}");
    // And by its place: the intent whose conversation holds it.
    let i = fx.team.intent.as_str();
    assert_eq!((whole["messages"]["names"][i]["kind"].clone(), whole["messages"]["names"][i]["name"].clone()), (json!("intent"), json!(format!("i{first}"))), "{whole}");
    // Out of quota: one row for the machine and each harness, since the earliest of the agents a
    // message waits for; the others wait for nothing.
    assert_eq!(needs["quota"], json!([
        {"machine": node::B, "harness": "claude", "since_ms": 1_767_139_200_000u64, "agents": 1},
        {"machine": node::B, "harness": "codex", "since_ms": 1_767_225_600_000u64, "agents": 2},
    ]));
    // Sign-in: one row for the machine and `codex`, since the earliest; quota is not one.
    assert_eq!(needs["sign_in"], json!([{"machine": fx.w.n.me.as_str(), "harness": "codex", "since_ms": 1_767_225_600_000u64, "agents": 2}]));
    // The same on the machine's card (page.md 6.2, 14.1): its harness, since the earliest, how many.
    let machines = ok(get(s.port, "/api/machines", &user));
    let this = machines["items"].as_array().unwrap().iter().find(|m| m["id"] == json!(fx.w.n.me.as_str())).unwrap();
    assert_eq!(this["sign_in"], json!([{"harness": "codex", "since_ms": 1_767_225_600_000u64, "agents": 2}]));
    for token in [&fx.manager, &fx.worker] {
        let a = get(s.port, "/api/needs", token);
        assert_eq!((a.status, a.json()["refused"]["params"]["row"].clone()), (403, json!("R1")), "{}", a.body);
    }
}

/// A machine's expired sign-ins are the user's, as "needs you" is: an agent's answer of the
/// machines carries none (permissions.md R3).
#[test]
fn a_machine_s_sign_ins_are_the_user_s_alone() {
    let (fx, s, _user) = serve_fx(waiting_for_the_user());
    for (who, token) in [("manager", &fx.manager), ("teamlead", &fx.teamlead), ("worker", &fx.worker), ("another intent's worker", &fx.other_worker)] {
        let m = ok(get(s.port, "/api/machines", token));
        let this = m["items"].as_array().unwrap().iter().find(|m| m["id"] == json!(fx.w.n.me.as_str())).unwrap().clone();
        assert!(m.get("socket").is_none(), "{who} read the socket");
        assert!(this.get("sign_in").is_none(), "{who} read: {this}");
    }
}

/// services.md 10: this machine's own row cannot be removed, whatever a browser sends.
#[test]
fn this_machine_s_own_row_is_not_removed_by_a_request() {
    let (fx, s, user) = serve_fx(Fx::with(|_, _, _| {}));
    let me = fx.w.n.me.as_str();
    let r = post(s.port, &format!("/api/machines/{me}/remove"), &user, &json!({}));
    assert_eq!((r.status, r.json()["refused"]["code"].clone()), (422, json!("projects.machine_here")), "{}", r.body);
    let m = ok(get(s.port, "/api/machines", &user));
    let this = m["items"].as_array().unwrap().iter().find(|m| m["id"] == json!(me)).unwrap().clone();
    assert_eq!(this["state"], json!("active"), "{this}");
}

// A denial has a retry option but holds no turn. Seed it directly so the test never races expiry.
fn pending_denial(w: &World, a: &AgentId) {
    use workriver::{agents, inputs};
    let request = inputs::Request {
        request: 1, turn: 1, source: None, kind: "denied".into(), summary: "retry".into(),
        cwd: None, why: None, why_kind: None,
        offer: inputs::Offer::Options(vec![inputs::Choice { id: "approve_retry".into(), label: None }]),
    };
    let g = w.n.row_of(a).generation;
    w.n.b.write(|u| inputs::raise(w.n.b,u,a,g,request.clone(),|u,id,text|
        agents::card(w.n.b,w.n.chat,u,a,id,text))).unwrap();
}

/// Read the offer before the write. Use a valid body even for a refused act.
fn check_act(s: &Serve, user: &str, project: &str, id: &str, act: &str, body: Value, allowed: bool) -> Answer {
    let find = |path: &str| whole(s, &format!("/api/projects/{project}/{path}"), user).into_iter().find(|r| r["id"] == id);
    let line = find("sidebar").or_else(|| find("intents?state=ended")).unwrap();
    let route = if act == "reopen" { "start-again".into() } else { act.replace('_', "-") };
    let answer = post(s.port, &format!("/api/intents/{id}/{route}"), user, &body);
    assert_eq!(answer.status, if allowed { 200 } else { 422 }, "{act}: {}", answer.body);
    assert_eq!(line["acts"].as_array().map(|acts| acts.contains(&json!(act))), Some(allowed), "{act}: {line}");
    answer
}

fn draft_act(act: &str, body: impl FnOnce(&Fx) -> Value, draft: bool, ended: bool) {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let made = ok(post(s.port, &format!("/api/projects/{p}/intents"), &user, &json!({"title":"draft","goal":"g"})));
    let id = made["intent"]["id"].as_str().unwrap();
    let body = body(&fx);
    check_act(&s, &user, p, id, act, body.clone(), draft);
    let other = if ended {
        let id = fx.finished.intent.as_str();
        ok(post(s.port, &format!("/api/intents/{id}/done"), &user, &json!({})));
        id
    } else {
        fx.team.intent.as_str()
    };
    check_act(&s, &user, p, other, act, body, !draft);
}

#[test]
fn offer_edit() { draft_act("edit", |_| json!({"title":"better"}), true, true); }

#[test]
fn offer_lead() { draft_act("lead", |_| json!({"harness":"claude"}), true, false); }

#[test]
fn offer_delegate() { draft_act("delegate", |fx| json!({"machine":fx.w.n.me.as_str()}), true, false); }

#[test]
fn offer_abandon() { draft_act("abandon", |_| json!({}), true, true); }

#[test]
fn offer_supersede() { draft_act("supersede", |_| json!({"title":"new","goal":"g"}), true, true); }

#[test]
fn offer_split() { draft_act("split", |_| json!({"title":"part","goal":"g"}), false, false); }

#[test]
fn offer_done() {
    let (fx, s, user) = served();
    for (team, allowed) in [(&fx.team, false), (&fx.finished, true)] {
        check_act(&s, &user, fx.w.project.as_str(), team.intent.as_str(), "done", json!({}), allowed);
    }
}

fn refused_done(prepare: impl FnOnce(&World, &AgentId), code: &str) {
    let mut id = String::new();
    let (fx, s, user) = serve_fx(Fx::with(|w, _, _| {
        let team = w.team("finished but not ready");
        w.work().finish_team(&team.tl, &team.intent, "handoff").unwrap();
        prepare(w, &team.lead.id);
        id = team.intent.to_string();
    }));
    let answer = check_act(&s, &user, fx.w.project.as_str(), &id, "done", json!({}), false);
    assert_eq!(answer.code(), code);
}

#[test]
fn offer_done_before_close() {
    // X3 closes an idle teamlead. A stopped one stays open.
    refused_done(|w, a| w.n.set_life(a, "stopped", false), "work.agent_not_closed");
}

#[test]
fn offer_done_with_pending_approval() {
    refused_done(|w, a| {
        w.n.set_life(a, "closed", false);
        pending_denial(w, a);
    }, "work.approval_pending");
}

#[test]
fn offer_start_again() {
    let (fx, s, user) = serve_fx(Fx::with(|w, team, _| w.n.set_life(&team.lead.id, "closed", true)));
    let lead = agent_row(&s, &fx.manager, fx.team.lead.id.as_str());
    let answer = post(s.port, &format!("/api/intents/{}/start-again", fx.team.intent), &fx.manager, &json!({}));
    assert_eq!(answer.status, 422, "{}", answer.body);
    assert_eq!(answer.code(), "work.teamlead_closed_by_user");
    assert_eq!(lead["start_again"], json!(false));
    for (team, allowed) in [(&fx.finished, false), (&fx.team, true)] {
        let agent = agent_row(&s, &user, team.lead.id.as_str());
        check_act(&s, &user, fx.w.project.as_str(), team.intent.as_str(), "start_again", json!({}), allowed);
        assert_eq!(agent["start_again"], json!(allowed));
    }
}

/// W13 with `reopen`: offered for a finished team's intent, done or not, in the sidebar and in
/// the ended list; never for an abandoned one, whose team stays `finished` (README 5.2).
#[test]
fn offer_reopen() {
    let (mut done, mut abandoned) = (String::new(), String::new());
    let (fx, s, user) = serve_fx(Fx::with(|w, _, _| {
        for (title, id) in [("done", &mut done), ("abandoned", &mut abandoned)] {
            let team = w.team(title);
            w.work().finish_team(&team.tl, &team.intent, "handoff").unwrap();
            w.n.set_life(&team.lead.id, "closed", false);
            *id = team.intent.to_string();
        }
        w.work().done(&w.mc, &IntentId::parse(&done).unwrap(), Some("shipped")).unwrap();
        w.work().abandon(&w.mc, &IntentId::parse(&abandoned).unwrap(), None).unwrap();
    }));
    let p = fx.w.project.as_str();
    let finished = fx.finished.intent.as_str();
    // Without `reopen` the route is the restart it was: it opens nothing that has ended.
    let route = |id: &str| format!("/api/intents/{id}/start-again");
    for (id, code) in [(finished, "work.team_ended"), (&done, "work.intent_not_delegated")] {
        assert_eq!(post(s.port, &route(id), &user, &json!({})).code(), code);
    }
    // The machine is only a reopening's.
    for body in [json!({"machine": fx.w.n.me.as_str()}), json!({"reopen": {"machine": "here"}}), json!({"reopen": {"other": 1}})] {
        assert_eq!(post(s.port, &route(finished), &user, &body).status, 422, "{body}");
    }
    let reopen = json!({"reopen": {}});
    for (id, allowed) in [(fx.team.intent.as_str(), false), (&abandoned, false), (finished, true), (&done, true), (&done, false)] {
        check_act(&s, &user, p, id, "reopen", reopen.clone(), allowed);
    }
    let one = ok(get(s.port, &format!("/api/intents/{done}"), &user));
    assert_eq!((&one["intent"]["state"], &one["intent"]["close_note"], &one["team"]["state"]), (&json!("delegated"), &json!("shipped"), &json!("working")), "{one}");
}

/// W10, but for a draft and a team under way (`offer_lead`): offered where its write takes it, in
/// the sidebar and in the ended list: a team whose teamlead has ended, to start again or to
/// reopen; not for an abandoned intent. (Every state, those the service does not leave as they
/// are too: tests/work.rs.)
#[test]
fn offer_lead_once_the_teamlead_has_ended() {
    let mut made = std::collections::BTreeMap::new();
    let (fx, s, user) = serve_fx(Fx::with(|w, team, _| {
        w.n.set_life(&team.lead.id, "closed", true);
        for title in ["closed", "done", "abandoned"] {
            let team = w.team(title);
            w.work().finish_team(&team.tl, &team.intent, "handoff").unwrap();
            w.n.set_life(&team.lead.id, "closed", false);
            match title {
                "done" => w.work().done(&w.mc, &team.intent, None).unwrap(),
                "abandoned" => { let _ = w.work().abandon(&w.mc, &team.intent, None).unwrap(); }
                _ => {}
            }
            made.insert(title, team.intent.to_string());
        }
    }));
    let of = |title: &str| if title == "closed by the user" { fx.team.intent.to_string() } else { made[title].clone() };
    for (title, allowed) in [("abandoned", false), ("closed by the user", true), ("closed", true), ("done", true)] {
        println!("{title}");
        check_act(&s, &user, fx.w.project.as_str(), &of(title), "lead", json!({"harness": "claude", "model": "opus"}), allowed);
        let lead = ok(get(s.port, &format!("/api/intents/{}", of(title)), &user))["intent"]["lead"].clone();
        assert_eq!(lead == json!({"harness": "claude", "model": "opus"}), allowed, "{title}: {lead}");
    }
}

#[test]
fn offer_manager_start_again() {
    let (fx, s, user) = served();
    for (project, manager, allowed) in [(&fx.w.project, &fx.w.manager.id, false), (&fx.ended_project, &fx.ended_manager, true)] {
        let m = agent_row(&s, &user, manager.as_str());
        let answer = post(s.port, &format!("/api/projects/{project}/start-again"), &user, &json!({}));
        assert_eq!(answer.status, if allowed { 200 } else { 422 }, "{}", answer.body);
        assert_eq!(m["start_again"], json!(allowed));
    }
}

/// The left column's numbers: each project's under-way count and needs-you number (gates
/// waiting and unread messages, over its channel and all its intents); in a project, each
/// intent's, how many ended, and the other projects' sum; the machines whose sign-in expired.
#[test]
fn the_left_columns_numbers_are_the_needs_counted() {
    let (fx, s, user) = serve_fx(waiting_for_the_user_and(close_reviewer));
    let p = fx.w.project.as_str();
    let unread = walk(&s, "/api/unread", &user, 200);
    let in_intent = |i: &str| unread.iter().filter(|m| m["place"]["channel"] == json!({"kind": "intent", "id": i})).count() as u64;
    let in_project = |p: &str| unread.iter().filter(|m| m["project"] == json!(p)).count() as u64;
    let projects = ok(get(s.port, "/api/projects", &user));
    let row = projects["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(p)).unwrap().clone();
    let sidebar = ok(get(s.port, &format!("/api/projects/{p}/sidebar"), &user));
    let intents = sidebar["items"].as_array().unwrap();
    assert_eq!(row["needs"], json!(in_project(p) + 1), "the gate and the unread: {row}");
    assert_eq!(row["under_way"], json!(intents.len()));
    assert!(in_intent(fx.team.intent.as_str()) >= 3);
    for i in intents {
        let id = i["id"].as_str().unwrap();
        let gates = u64::from(id == fx.team.intent.as_str());
        assert_eq!(i["needs"], json!(in_intent(id) + gates), "{id}");
    }
    assert_eq!(sidebar["ended"], json!(whole(&s, &format!("/api/projects/{p}/intents?state=ended"), &user).len()));
    let others: u64 = projects["items"].as_array().unwrap().iter().filter(|r| r["id"] != json!(p)).map(|r| r["needs"].as_u64().unwrap()).sum();
    assert_eq!(sidebar["others_need"], json!(others));
    assert_eq!(projects["signed_out_machines"], json!(1));
    // An intent's tasks by state (R7): as many as its task list has.
    let i = fx.team.intent.as_str();
    let counts = ok(get(s.port, &format!("/api/intents/{i}"), &user))["task_counts"].clone();
    let tasks = whole(&s, &format!("/api/intents/{i}/tasks"), &user);
    assert_eq!(counts.as_object().unwrap().values().map(|n| n.as_u64().unwrap()).sum::<u64>(), tasks.len() as u64, "{counts}");
    assert_eq!(counts["waiting"], json!(tasks.iter().filter(|t| t["state"] == json!("waiting")).count()));
    assert_eq!(ok(get(s.port, &format!("/api/intents/{i}"), &fx.worker))["task_counts"], counts, "the worker of the intent: R7");
}

/// A project's reads carry its manager's line, the role's one row whether it runs or is closed
/// (data.md 6.1), as `agents/{id}` has it; the list's rows its ended count beside its under-way
/// one (page.md 4, 6.1, 14.1).
#[test]
fn a_project_s_reads_carry_its_manager_and_its_ended_count() {
    let (fx, s, user) = serve_fx(waiting_for_the_user());
    // One intent ended, so the count read is not the nothing a missing one would give.
    let p = fx.w.project.as_str();
    let last = whole(&s, &format!("/api/projects/{p}/sidebar"), &user).last().unwrap()["id"].as_str().unwrap().to_string();
    ok(post(s.port, &format!("/api/intents/{last}/abandon"), &user, &json!({})));
    let rows = ok(get(s.port, "/api/projects", &user));
    let row = |p: &ProjectId| rows["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(p.as_str())).cloned().unwrap();
    let manager_of = |p: &ProjectId| fx.w.n.b.read(|v| Ok::<_, workriver::access::Error>(workriver::agents::role(fx.w.n.b, v, p, None)?.unwrap().id)).unwrap();
    for (p, state) in [(&fx.w.project, None), (&fx.ended_project, Some("closed"))] {
        let id = manager_of(p);
        let agent = ok(get(s.port, &format!("/api/agents/{}", id.as_str()), &user))["agent"].clone();
        let r = row(p);
        assert_eq!(r["manager_agent"], agent, "{r}");
        if let Some(state) = state {
            assert_eq!(agent["state"], json!(state));
        }
        let ended = whole(&s, &format!("/api/projects/{}/intents?state=ended", p.as_str()), &user).len();
        assert_eq!(r["ended"], json!(ended), "{r}");
        // The project's own read, the user's and its manager's (R2 with R12).
        assert_eq!(ok(get(s.port, &format!("/api/projects/{}", p.as_str()), &user))["manager"], agent);
    }
    assert_eq!(row(&fx.w.project)["ended"], json!(1));
    assert_eq!(ok(get(s.port, &format!("/api/projects/{}", fx.w.project.as_str()), &fx.manager))["manager"]["id"], json!(manager_of(&fx.w.project).as_str()));
}

/// The gates that need the user are those of intents under way: abandoning an intent takes
/// its waiting gate out of "needs you" and out of its project's number (page.md 7.2: a row
/// leaves when its source settles).
#[test]
fn a_gate_of_an_abandoned_intent_needs_nobody() {
    // The intent's teamlead is closed from the start. To one that lives the abandoning is a message,
    // and the user may be told that it did not take effect, at any moment after it or never: one
    // unread more, between two of the reads here.
    let (fx, s, user) = serve_fx(waiting_for_the_user_and(|w, team| {
        w.n.set_life(&team.lead.id, "closed", true);
        close_reviewer(w, team);
    }));
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    // The gates, and whether this intent is there as one without a teamlead.
    let needs = || {
        let needs = ok(get(s.port, "/api/needs", &user));
        let leads = needs["leads"].as_array().unwrap().iter().map(|l| l["intent"].clone()).collect::<Vec<_>>();
        (needs["gates"].as_array().unwrap().len(), leads)
    };
    let number = || ok(get(s.port, "/api/projects", &user))["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(p)).unwrap()["needs"].clone();
    let unread = || walk(&s, "/api/unread", &user, 200).iter().filter(|m| m["project"] == json!(p)).count() as u64;
    let counted = || {
        let row = ok(get(s.port, "/api/projects", &user))["items"].as_array().unwrap().iter().find(|r| r["id"] == json!(p)).unwrap()["under_way"].as_u64().unwrap();
        (row, ok(get(s.port, &format!("/api/projects/{p}/sidebar"), &user))["ended"].as_u64().unwrap())
    };
    assert_eq!((needs(), number()), ((1, vec![json!(i)]), json!(unread() + 2)));
    let (under_way, ended) = counted();
    ok(post(s.port, &format!("/api/intents/{i}/abandon"), &user, &json!({})));
    assert_eq!((needs(), number()), ((0, vec![]), json!(unread())), "the gate needs nobody now");
    // The intent is counted as ended now, not as under way.
    assert_eq!(counted(), (under_way - 1, ended + 1));
    assert_eq!(ended + 1, whole(&s, &format!("/api/projects/{p}/intents?state=ended"), &user).len() as u64);
}

/// What waits in an archived project is in no row and no number (decided by the user
/// 2026-12-09; archiving is not refused): a project with a gate and unread messages is
/// archived, and "needs you", the other project's sum and the unread list lose them. A needs
/// page that ended inside it hands over to `GET /api/unread` with the open projects' rows,
/// none lost and none twice.
#[test]
fn what_waits_in_an_archived_project_needs_nobody() {
    let fx = Fx::with(|w, team, _| {
        let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
        let other: String = w.n.raw().query_row("SELECT id FROM project WHERE title = 'ended'", [], |r| r.get(0)).unwrap();
        let there = workriver_chat::Place::main(workriver_chat::Channel::Project(ProjectId::parse(&other).unwrap()));
        let system = workriver_chat::Scope { who: workriver_chat::Who::System, read: workriver_chat::Places::All, post: workriver_chat::Places::All };
        w.n.b
            .write(|u| -> Result<(), workriver::access::Error> {
                let v = <workriver::store::Sqlite as Backend>::view(u);
                let scope = workriver::access::chat::scope(&team.tl.principal(v)?)?;
                for k in 1..=2 {
                    w.n.chat.post_quiet(u, &scope, place.clone(), &format!("here {k}"), workriver_chat::Quiet::Human, None, None)?;
                    w.n.chat.post_quiet(u, &system, there.clone(), &format!("there {k}"), workriver_chat::Quiet::Human, None, None)?;
                }
                Ok(())
            })
            .unwrap();
    });
    let (fx, s, user) = serve_fx(fx);
    let (p, other) = (fx.w.project.as_str(), fx.ended_project.as_str());
    assert!(p < other, "the unread list's order: the archived project first");
    let others_need = || ok(get(s.port, &format!("/api/projects/{other}/sidebar"), &user))["others_need"].clone();
    let in_other = || walk(&s, "/api/unread", &user, 200).iter().filter(|m| m["project"] == json!(other)).count();
    let gates = ok(get(s.port, "/api/needs", &user))["gates"].clone();
    assert_eq!(gates.as_array().unwrap().len(), 1, "{gates}");
    assert_ne!(others_need(), json!(0));
    assert_eq!(in_other(), 2);
    // A first page that ends inside the project, then the project archived.
    let first = ok(get(s.port, "/api/needs?limit=1", &user))["messages"].clone();
    assert_eq!(first["items"][0]["project"], json!(p), "{first}");
    let next = first["next"].as_str().expect("more remains").to_string();
    ok(post(s.port, &format!("/api/projects/{p}/archive"), &user, &json!({})));
    let needs = ok(get(s.port, "/api/needs", &user));
    assert_eq!(needs["gates"], json!([]));
    assert!(needs["messages"]["items"].as_array().unwrap().iter().all(|m| m["project"] == json!(other)), "{needs}");
    assert_eq!(others_need(), json!(0));
    assert!(ok(get(s.port, "/api/projects", &user))["items"].as_array().unwrap().iter().all(|r| r["id"] != json!(p)));
    let after = walk(&s, "/api/unread", &user, 200);
    assert_eq!(texts(&after), ["there 1", "there 2"], "the open projects' rows only");
    let mut rest = Vec::new();
    let mut at = Some(next);
    while let Some(a) = at {
        let page = ok(get(s.port, &format!("/api/unread?limit=1&after={a}"), &user));
        rest.extend(page["items"].as_array().unwrap().iter().cloned());
        at = page["next"].as_str().map(str::to_string);
    }
    assert_eq!(rest, after, "the rest, whole and once");
}

/// [`Fx`] with a request pending of the worker, asked while it does a task of the first
/// intent: the worker's task.
fn with_requests() -> (Fx, TaskId) {
    let got = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, worker| {
        let task = w.task(team, Kind::Implement, None);
        w.work().assign(&team.tl, &task, &worker.0.id).unwrap();
        w.work().start_task(&worker.1, &task).unwrap();
        w.n.ask(&worker.0.id, 1);
        *got.borrow_mut() = Some(task);
    });
    (fx, got.into_inner().unwrap())
}

/// An approval pending is a row of "needs you" (page.md 7.2), the user's alone (R1): the
/// request with its answers (R10), its agent, the task its agent is doing by its page name,
/// since when, oldest first. It counts on the left (page.md 4) for its intent and its project;
/// a manager's, which has no intent, for its project alone. What waits in an abandoned intent
/// needs nobody (the user, 2026-12-09): abandoning the intent takes the worker's out of the
/// rows and the numbers, and the manager's stays.
#[test]
fn an_approval_pending_needs_the_user_and_counts_where_its_agent_is() {
    let (fx, task) = with_requests();
    let (fx, s, user) = serve_fx(fx);
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    // The manager's, of the start the daemon gave it: its harness asks when told to.
    ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("project:{p}"), "text": "ask", "draft": workriver::ids::DraftId::new().as_str()})));
    let until = Instant::now() + Duration::from_secs(60);
    while ok(get(s.port, "/api/needs", &user))["approvals"].as_array().unwrap().len() < 2 {
        assert!(Instant::now() < until, "the manager's request in time");
        std::thread::sleep(Duration::from_millis(50));
    }
    let pending: Vec<(String, String)> = {
        let db = store(&fx);
        let mut st = db.prepare("SELECT id, agent_id FROM approval WHERE state = 'pending' ORDER BY created_at, id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let (worker, manager) = (fx.worker_id.as_str(), fx.w.manager.id.as_str());
    assert_eq!(pending.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>(), [worker, manager], "both wait, the worker's first");
    let needs = ok(get(s.port, "/api/needs", &user));
    let rows = needs["approvals"].as_array().unwrap();
    let task_no = ok(get(s.port, &format!("/api/tasks/{}", task.as_str()), &user))["task"]["no"].as_i64().unwrap();
    let name = |a: &str| ok(get(s.port, &format!("/api/agents/{a}"), &user))["agent"]["name"].clone();
    for (row, (id, agent)) in rows.iter().zip(&pending) {
        let mut alone = ok(get(s.port, &format!("/api/approvals/{id}"), &user))["approval"].clone();
        alone.as_object_mut().unwrap().remove("answers");
        assert_eq!(row["approval"], alone, "the request as R10 gives it, without its answers");
        assert_eq!((row["agent"].as_str(), row["agent_name"].clone(), row["project"].as_str()), (Some(agent.as_str()), name(agent), Some(p)), "{row}");
        assert!(row["since"].is_string(), "{row}");
    }
    assert_eq!(rows.len(), 2, "{needs}");
    assert_eq!((rows[0]["intent"].as_str(), rows[0]["task"].clone()), (Some(i), json!({"id": task.as_str(), "name": format!("i{}#{task_no}", intent_no(&s, &user, &fx.team.intent))})));
    assert_eq!((rows[1]["intent"].clone(), rows[1]["task"].clone()), (Value::Null, Value::Null), "the manager's: no intent, no task");
    for token in [&fx.manager, &fx.worker] {
        let r = get(s.port, "/api/needs", token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("R1")), "{}", r.body);
    }
    ok(post(s.port, &format!("/api/intents/{i}/abandon"), &user, &json!({})));
    let needs = ok(get(s.port, "/api/needs", &user));
    let rows = needs["approvals"].as_array().unwrap();
    assert_eq!(rows.iter().map(|r| r["agent"].as_str().unwrap()).collect::<Vec<_>>(), [manager], "{needs}");
}

/// A task's card names the event it shows, not only the task (page.md 8.1): the task made
/// (its thread's root), assigned, delivered, a gate waiting, a gate answered; each carries the
/// task by R7. A finding's card carries the finding by R7: its level, text, state and decision.
#[test]
fn a_task_s_card_names_its_event_and_a_finding_s_card_carries_the_finding() {
    let w = World::new();
    let team = w.team("first");
    let (worker, worker_caller) = w.worker(&team, &model("codex", None));
    let done = w.delivered(&team, Kind::Implement, None, &worker.id, &worker_caller, None);
    let review = w.task(&team, Kind::Review, None);
    let _ = w.work().assign(&team.tl, &review, &worker.id).unwrap();
    let _ = w.work().start_task(&worker_caller, &review).unwrap();
    let _ = w.work().deliver(&worker_caller, &review, &Delivery { outputs: vec!["seen".into()], findings: vec![finding(Level::P1, "it breaks")], reviewed_sha: Some(sha("a1")) }).unwrap();
    let gate = w.task(&team, Kind::Gate, None);
    w.pass();
    let _ = workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, workriver::work::Verdict::Done(None), Ok(&[])).unwrap();
    let kinds = |task: &TaskId| -> Vec<(String, Option<String>)> {
        let root = w.n.b.read(|v| views::task(w.n.b, v, w.n.others, &w.user, task)).unwrap().detail.task.thread_root;
        let channel = workriver_chat::Channel::Intent(team.intent.clone());
        let read = |place: workriver_chat::Place| {
            w.n.b
                .read(|v| {
                    let scope = workriver::access::chat::scope(&w.user.principal(v)?)?;
                    let page = w.n.chat.read(v, &scope, place.clone(), None, 50).unwrap();
                    views::messages(w.n.b, v, w.n.chat, &w.user, page.messages)
                })
                .unwrap()
        };
        let got = read(workriver_chat::Place::thread(channel, root));
        got.items
            .iter()
            .filter_map(|m| {
                let r = m.message.record.clone()?;
                let carried = match r.kind.as_str() {
                    "finding" => got.records.findings[&r.id].as_ref().map(|f| f.text.clone()),
                    _ => got.records.tasks[&r.id].as_ref().map(|t| t.id.to_string()),
                };
                Some((r.kind, carried))
            })
            .collect()
    };
    let id = |t: &TaskId| Some(t.to_string());
    assert_eq!(kinds(&done), [("task".into(), id(&done)), ("assigned".into(), id(&done)), ("delivered".into(), id(&done))]);
    assert_eq!(kinds(&review), [("task".into(), id(&review)), ("assigned".into(), id(&review)), ("delivered".into(), id(&review)), ("finding".into(), Some("it breaks".into()))]);
    assert_eq!(kinds(&gate), [("task".into(), id(&gate)), ("gate".into(), id(&gate)), ("gate_answered".into(), id(&gate))]);
}

/// A page of messages carries each record its cards show once, by id, however many messages name
/// it, and it is read and held once while the page is made (R2b, R7, R8, R10, R21); of a record, what a
/// card draws and no more. Each record here has a text or a title of its own that is long.
#[test]
fn a_page_carries_reads_and_holds_each_record_once() {
    const LONG: usize = 200 * 1024;
    let w = World::new();
    let team = w.team("first");
    let (worker, wc) = w.worker(&team, &model("codex", None));
    let title = format!("read it {}", "title ".repeat(LONG / 6));
    let task = w.work().add_task(&team.tl, &team.intent, &NewTask { text: "asked ".repeat(LONG / 6), ..w.new_task(&team, Kind::Review, &title) }).unwrap();
    let _ = w.work().assign(&team.tl, &task, &worker.id).unwrap();
    let root = w.n.b.read(|v| views::task(w.n.b, v, w.n.others, &w.user, &task)).unwrap().detail.task.thread_root;
    let thread = workriver_chat::Place::thread(workriver_chat::Channel::Intent(team.intent.clone()), root);
    // What a page of `place`, each message named `times` over, carries on the wire beside the
    // messages' own texts, what it holds of records before that, and how often it reads `sql`.
    struct Page { kinds: Vec<String>, wire: Value, beside: usize, held: usize, reads: u64 }
    let page = |place: &workriver_chat::Place, times: usize, sql: &str| {
        w.n.b.read(|v| {
            let scope = workriver::access::chat::scope(&w.user.principal(v)?)?;
            let page = w.n.chat.read(v, &scope, place.clone(), None, 100).unwrap().messages;
            let named: Vec<_> = page.iter().flat_map(|m| std::iter::repeat_n(m.clone(), times)).collect();
            let texts: usize = named.iter().map(|m| m.text.len()).sum();
            let mut got = None;
            let reads = node::statements_holding(v, sql, || got = Some(views::messages(w.n.b, v, w.n.chat, &w.user, named)));
            let got = got.unwrap()?;
            let r = &got.records;
            assert!(r.approvals.is_empty());
            let held = format!("{:?}{:?}{:?}{:?}{:?}", r.tasks, r.findings, r.todos, r.rules, r.schedules).len();
            let wire = serde_json::to_value(workriver::http::wire::chat::MessageItems::from(&got)).unwrap();
            Ok::<_, workriver::access::Error>(Page { kinds: page.into_iter().filter_map(|m| m.record.map(|r| r.kind)).collect(), beside: wire.to_string().len() - texts, wire, held, reads })
        }).unwrap()
    };
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>();
    let set = |k: &[&str]| k.iter().map(ToString::to_string).collect::<std::collections::BTreeSet<_>>();
    // Beside its record's one copy, a message has room for its own fields and names.
    const EACH: usize = 1500;

    // A task: a long title, many short notices.
    for k in 0..25 {
        w.work().add_note(&w.user, &task, &format!("{k}")).unwrap();
    }
    let got = page(&thread, 1, "FROM task WHERE id = ?1");
    let n = got.kinds.len();
    assert_eq!(got.kinds.iter().filter(|k| *k == "task_noted").count(), 25);
    assert!(got.beside < 2 * title.len() + n * EACH, "{} bytes, the title is in the names too", got.beside);
    assert!(got.held < title.len() + 8 * 1024, "{} bytes held", got.held);
    assert_eq!(got.reads, 1);
    assert_eq!(keys(&got.wire["items"][0]["record"]), set(&["kind", "id"]));
    assert_eq!(keys(&got.wire["records"]), set(&["tasks", "findings", "todos", "rules", "schedules", "approvals"]));
    let card = &got.wire["records"]["tasks"][task.as_str()];
    let always = ["id", "intent", "no", "kind", "title", "state", "agent", "thread_root", "reviewed_sha", "result", "subkind"];
    assert_eq!(keys(card), set(&always));

    // A finding: long, noted many times.
    w.work().start_task(&wc, &task).unwrap();
    let long = workriver::work::NewFinding { text: "found ".repeat(LONG / 6), ..finding(Level::P1, "x") };
    let f = w.work().deliver(&wc, &task, &Delivery { outputs: vec!["seen".into()], findings: vec![long], reviewed_sha: Some(sha("a1")) }).unwrap();
    for k in 0..25 {
        w.work().add_note_with(&w.user, &workriver::work::NoteOn::Finding(&f[0]), &format!("and {k}"), &[]).unwrap();
    }
    w.work().decide(&team.tl, &f[0], workriver::work::FindingState::Accepted, Some("right")).unwrap();
    let got = page(&thread, 1, "FROM finding WHERE id = ?1");
    assert_eq!(got.kinds.iter().filter(|k| *k == "finding_noted").count(), 25);
    assert!(got.beside < 2 * title.len() + got.kinds.len() * EACH, "{} bytes", got.beside);
    assert!(got.held < title.len() + LONG + 8 * 1024, "{} bytes held", got.held);
    assert_eq!(got.reads, 1);
    assert_eq!(keys(&got.wire["records"]["findings"][f[0].as_str()]), set(&["id", "task", "name", "state"]));
    assert_eq!(keys(&got.wire["records"]["tasks"][task.as_str()]), set(&[&always[..], &["counted"]].concat()));

    // Many findings of one review, each with a card of its own: the review is read once for them
    // and for its own card, also where no card shows it, and then it is no part of the answer.
    let (second, sc) = w.worker(&team, &model("codex", None));
    let review = w.work().add_task(&team.tl, &team.intent, &NewTask { text: "asked ".repeat(LONG / 6), ..w.new_task(&team, Kind::Review, "read it again") }).unwrap();
    let _ = w.work().assign(&team.tl, &review, &second.id).unwrap();
    w.work().start_task(&sc, &review).unwrap();
    let found = (0..25).map(|k| finding(Level::P2, &format!("{k}"))).collect();
    let made = w.work().deliver(&sc, &review, &Delivery { outputs: vec!["seen".into()], findings: found, reviewed_sha: Some(sha("a1")) }).unwrap();
    let root = w.n.b.read(|v| views::task(w.n.b, v, w.n.others, &w.user, &review)).unwrap().detail.task.thread_root;
    let thread = workriver_chat::Place::thread(workriver_chat::Channel::Intent(team.intent.clone()), root);
    let got = page(&thread, 1, "FROM task WHERE id = ?1");
    assert_eq!((got.kinds.iter().filter(|k| *k == "finding").count(), got.wire["records"]["findings"].as_object().unwrap().len()), (25, 25), "{:?}", got.kinds);
    assert_eq!((got.reads, got.wire["records"]["tasks"].as_object().unwrap().len()), (1, 1));
    assert!(got.held < 25 * 1024, "{} bytes held", got.held);
    let alone = |caller: &Calling| w.n.b.read(|v| {
        let scope = workriver::access::chat::scope(&caller.principal(v)?)?;
        let cards: Vec<_> = w.n.chat.read(v, &scope, thread.clone(), None, 100).unwrap().messages.into_iter().filter(|m| m.record.as_ref().is_some_and(|r| r.kind == "finding")).collect();
        let mut got = None;
        let reads = node::statements_holding(v, "FROM task WHERE id = ?1", || got = Some(views::messages(w.n.b, v, w.n.chat, caller, cards)));
        Ok::<_, workriver::access::Error>((reads, got.unwrap()?.records))
    }).unwrap();
    let (reads, records) = alone(&w.user);
    assert_eq!((reads, records.tasks.len(), records.findings.values().flatten().count()), (1, 0, made.len()));

    // A to-do started, its message named over and over, as `messages?ids=` may.
    let todo = projects::add_todo(w.n.b, &w.user, &w.project, &projects::NewTodo { title: "later".into(), text: "later ".repeat(LONG / 6), ..Default::default() }).unwrap();
    projects::start_todo(w.n.b, &w.user, &todo, &w.n.work(&w.here)).unwrap();
    let project = workriver_chat::Place::main(workriver_chat::Channel::Project(w.project.clone()));
    let got = page(&project, 20, "FROM todo WHERE id = ?1");
    assert!(got.kinds.iter().any(|k| k == "todo"), "{:?}", got.kinds);
    assert_eq!(got.wire["items"].as_array().unwrap().len(), 20 * got.kinds.len());
    assert!(got.held < LONG + 8 * 1024, "{} bytes held", got.held);
    assert!(got.beside < 20 * got.kinds.len() * EACH, "{} bytes", got.beside);
    assert_eq!(got.reads, 1);
    assert_eq!(keys(&got.wire["records"]["todos"][todo.as_str()]), set(&["id", "intent"]));

    // A suggested text of the rules and the notice of its answer, both of one version, over and
    // over: which of the three texts it is, and nothing of what it says.
    let p = projects::propose_rules(w.n.b, &w.mc, &w.project, projects::Audience::Leads, 0, &"rule ".repeat(3000), "why", &w.work()).unwrap();
    projects::answer_rules(w.n.b, &w.user, &p.id, true, &w.work()).unwrap();
    let thread = workriver_chat::Place::thread(workriver_chat::Channel::Project(w.project.clone()), p.message);
    let got = page(&thread, 20, "FROM project_rules WHERE id = ?1");
    assert_eq!(got.kinds, ["rules", "rules"]);
    assert_eq!(got.reads, 1);
    assert!(got.held < 1024, "{} bytes held", got.held);
    assert!(got.beside < 20 * got.kinds.len() * EACH, "{} bytes", got.beside);
    assert_eq!(got.wire["records"]["rules"], json!({p.id.as_str(): {"audience": "leads"}}));

    // A suggested schedule and the notice of its answer: what became of it, and nothing of what it says.
    let rule = projects::ScheduleRule::Every { minutes: 30 };
    let s = projects::propose_schedule(w.n.b, &w.mc, &w.project, &"look ".repeat(400), rule, "why", None, &w.work()).unwrap();
    projects::answer_schedule(w.n.b, &w.user, &s.id, false, &w.work()).unwrap();
    let thread = workriver_chat::Place::thread(workriver_chat::Channel::Project(w.project.clone()), s.message);
    let got = page(&thread, 20, "FROM schedule s WHERE s.id = ?1");
    assert_eq!(got.kinds, ["schedule_suggestion", "schedule_suggestion"]);
    assert_eq!(got.reads, 1);
    assert!(got.held < 1024, "{} bytes held", got.held);
    assert!(got.beside < 20 * got.kinds.len() * EACH, "{} bytes", got.beside);
    assert_eq!(got.wire["records"]["schedules"], json!({s.id.as_str(): {"state": "declined"}}));
}

/// What became of a message the user sent to an agent (R24, page.md section 9) is part of the
/// message for the user alone: the word, beside a waiting message its place among those that
/// wait (behind the one in progress), "take back" on a waiting one and "asked" once asked; in
/// progress, how long; a harness that cannot be used beside the state last stated, begun and
/// waiting alike. Read through `views::messages` on the world, whose rows a test can move.
#[test]
fn the_user_reads_what_became_of_each_message_sent_to_an_agent() {
    use views::said::{Beside, Said, TakeBack, Word};
    let w = World::new();
    let team = w.team("first");
    let (worker, worker_caller) = w.worker(&team, &model("codex", None));
    let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
    let sent = sent_to(&w, &place, &worker.id, 3);
    w.n.b.write(|u| w.n.chat.request_void(u, &workriver::access::chat::scope(&w.user.principal(<workriver::store::Sqlite as Backend>::view(u)).unwrap()).unwrap(), sent[2].clone())).unwrap();
    let raw = w.n.raw();
    raw.execute("UPDATE agent SET state = 'working' WHERE id = ?1", workriver::store::rusqlite::params![worker.id.as_str()]).unwrap();
    raw.execute("UPDATE delivery SET state = 'begun', begun_at = '2026-01-01T00:00:00Z' WHERE thing_id = ?1", workriver::store::rusqlite::params![sent[0].as_str()]).unwrap();
    // Each waiting row's own time, known: what "since" says of it.
    for (id, at) in [(&sent[1], "2026-01-01T00:01:00Z"), (&sent[2], "2026-01-01T00:02:00Z")] {
        raw.execute("UPDATE delivery SET created_at = ?2 WHERE thing_id = ?1", workriver::store::rusqlite::params![id.as_str(), at]).unwrap();
    }
    let said = |caller: &Calling| -> Vec<Option<Said>> {
        let items = w.n.b.read(|v| {
            let scope = workriver::access::chat::scope(&caller.principal(v)?)?;
            let page = w.n.chat.read(v, &scope, place.clone(), None, 50).unwrap();
            views::messages(w.n.b, v, w.n.chat, caller, page.messages)
        });
        let items = items.unwrap().items;
        sent.iter().map(|id| items.iter().find(|m| &m.message.id == id).expect("in its channel").delivery.clone()).collect()
    };
    let mine = said(&w.user);
    let message = |word, beside, since, take_back| Some(Said { kind: workriver::delivery::Kind::Message, agent: worker.id.clone(), word, reason: None, beside, since, take_back });
    assert_eq!(
        mine,
        vec![
            message(Word::InProgress, None, Some("2026-01-01T00:00:00Z".into()), None),
            message(Word::NotDelivered, Some(Beside::Place(1)), Some("2026-01-01T00:01:00Z".into()), Some(TakeBack::Offered)),
            message(Word::NotDelivered, Some(Beside::Place(2)), Some("2026-01-01T00:02:00Z".into()), Some(TakeBack::Asked)),
        ]
    );
    // Its harness cannot be used: beside the state last stated, begun and waiting alike.
    raw.execute("UPDATE agent SET unusable_reason = 'quota', unusable_since = '2026-01-02T00:00:00Z' WHERE id = ?1", workriver::store::rusqlite::params![worker.id.as_str()]).unwrap();
    let unusable = Some(Beside::Unusable { reason: "quota".into(), since: std::time::UNIX_EPOCH + Duration::from_secs(1_767_312_000) });
    let now = said(&w.user);
    assert_eq!(now.iter().map(|s| s.clone().map(|s| (s.word, s.beside))).collect::<Vec<_>>(), vec![Some((Word::InProgress, unusable.clone())), Some((Word::NotDelivered, unusable.clone())), Some((Word::NotDelivered, unusable))]);
    // Nobody else reads it (R24 is the user's).
    assert_eq!(said(&worker_caller), vec![None, None, None]);
    assert_eq!(said(&team.tl), vec![None, None, None]);
}

/// `n` messages from the user to `agent` at `place`: their ids, in the order written.
fn sent_to(w: &World, place: &workriver_chat::Place, agent: &AgentId, n: usize) -> Vec<MessageId> {
    w.n.b
        .write(|u| -> Result<Vec<MessageId>, workriver::access::Error> {
            let scope = workriver::access::chat::scope(&w.user.principal(<workriver::store::Sqlite as Backend>::view(u))?)?;
            (1..=n).map(|k| Ok(post_to(w.n.chat, u, &scope, place.clone(), &format!("to the worker {k}"), workriver_chat::Recipient::Agent(agent.clone()))?)).collect()
        })
        .unwrap()
}

/// A message's delivery is in its answer for the user, as codes; an agent's answer for the
/// same channel has none.
#[test]
fn a_messages_delivery_is_served_to_the_user_alone() {
    let got = std::cell::RefCell::new(Vec::new());
    let fx = Fx::with(|w, team, (worker, _)| {
        let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(team.intent.clone()));
        *got.borrow_mut() = sent_to(w, &place, &worker.id, 1);
    });
    let sent = got.into_inner();
    let (fx, s, user) = serve_fx(fx);
    let path = format!("/api/chat?place=intent:{}", fx.team.intent.as_str());
    let of = |token: &str| ok(get(s.port, &path, token))["messages"].as_array().unwrap().iter().find(|m| m["id"] == json!(sent[0].as_str())).cloned().expect("in its channel");
    let mine = of(&user)["delivery"].clone();
    assert_eq!((mine["kind"].clone(), mine["agent"].clone(), mine["word"].clone(), mine["take_back"].clone()), (json!("message"), json!(fx.worker_id.as_str()), json!("not_delivered"), json!("offered")), "{mine}");
    assert!(mine["since"].is_string() && mine["beside"]["kind"].is_string(), "{mine}");
    // A message named twice is answered twice, each with its delivery.
    let m = sent[0].as_str();
    let twice = ok(get(s.port, &format!("/api/messages?ids={m},{m}"), &user))["items"].clone();
    assert_eq!((twice[0]["delivery"].clone(), twice[1]["delivery"].clone()), (mine.clone(), mine.clone()), "{twice}");
    for token in [&fx.manager, &fx.teamlead, &fx.worker] {
        assert!(of(token).get("delivery").is_none());
    }
}

// --- A4: an agent's output (R13) ---

#[test]
fn output_through_a_link_above_the_data_directory_reaches_the_page_and_its_frames() {
    let mut fx = with_dirs();
    let alias = fx._dir.path().join("alias");
    std::os::unix::fs::symlink(".", &alias).unwrap();
    fx.data = alias.join("data");
    node::here(&fx.data, &fx.data, 0);
    let (fx, s, user) = serve_fx(fx);
    let url = format!("/api/agents/{}/output", fx.team.lead.id);
    let until = Instant::now() + workriver::agents::sidecars::Bounds::default().launch + Duration::from_secs(3);
    let first = loop {
        let page = ok(get(s.port, &url, &user));
        assert!(page["stopped"].is_null(), "{page}");
        assert!(Instant::now() < until, "no row of the teamlead's output: {page}");
        if let Some(row) = page["items"].as_array().unwrap().first() { break row.clone() }
        std::thread::sleep(Duration::from_millis(100));
    };
    let raw = ok(get(s.port, &format!("{url}?raw=1"), &user));
    let row = ok(get(s.port, &format!("{url}?row={}", first["seq"]), &user));
    assert_eq!(row["item"]["kind"], first["kind"]);
    assert_eq!(row["item"]["seq"], first["seq"]);
    assert!(raw["items"].as_array().unwrap().contains(&row["item"]), "{raw}");
}

#[test]
fn both_services_refuse_a_data_directory_ending_in_dot_dot() {
    let root = TempDir::new().unwrap();
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let child = root.path().join("child");
    std::fs::create_dir(&child).unwrap();
    let path = child.join("..");
    for role in ["serve", "machine"] {
        let (success, _, why) = run(&[role, "--data", path.to_str().unwrap()], &[]);
        assert!(!success && why.contains("must end in a name"), "{role}: {why}");
    }
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn both_services_refuse_a_link_at_the_data_directory_itself() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    let link = root.path().join("link");
    std::fs::create_dir(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&data, &link).unwrap();
    for role in ["serve", "machine"] {
        for path in [&link, &link.join("")] {
            let (success, _, why) = run(&[role, "--data", path.to_str().unwrap()], &[]);
            assert!(!success && why.contains("must be a directory of this account"), "{role}: {why}");
            assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
        }
    }
}

/// Every page of an agent's output, from the end back to its first row, as `who` reads them.
fn output_back(s: &Serve, token: &str, agent: &str, limit: usize) -> Vec<Value> {
    let mut path = format!("/api/agents/{agent}/output?limit={limit}");
    let mut rows: Vec<Value> = Vec::new();
    loop {
        let p = ok(get(s.port, &path, token));
        let mut page = p["items"].as_array().unwrap().clone();
        page.extend(rows);
        rows = page;
        match p["older"].as_str() {
            Some(older) => path = format!("/api/agents/{agent}/output?limit={limit}&before={older}"),
            None => return rows,
        }
    }
}

/// The output's pages are read by the page's one protocol (rule 4): positions the service
/// gave, passed back as they are; `older` and `newer` only when more remains that way, `upto`
/// always; a row's frame asked by its `seq`.
#[test]
fn an_agents_output_is_read_in_pages_both_ways_and_its_frames_only_when_asked() {
    let (fx, s, user) = served_up();
    tell_the_teamlead(&fx, &s, &[]);
    let lead = fx.team.lead.id.as_str();
    let until = Instant::now() + Duration::from_secs(60);
    let whole = loop {
        let p = ok(get(s.port, &format!("/api/agents/{lead}/output"), &user));
        if p["items"].as_array().unwrap().iter().any(|r| r["kind"] == json!("turn") && r["body"]["ended"].is_object() || r["kind"] == json!("message")) {
            break p;
        }
        assert!(Instant::now() < until, "the teamlead's turn: {p}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let all = whole["items"].as_array().unwrap().clone();
    assert!(all.len() > 3 && all.iter().all(|r| r.get("raw").is_none() && r["kind"] != json!("frame")), "{whole}");
    assert!(whole["upto"].is_string() && whole.get("older").is_none() && whole.get("newer").is_none() && whole.get("end").is_none(), "the last rows from the first, read to the end: {whole}");
    // Back a row at a time: the same rows, each once; the oldest page (the first row, no
    // `older`: no position that reads nothing) has the `upto` a read forward goes on from.
    let back = output_back(&s, &user, lead, 1);
    assert_eq!(back[..all.len()], all[..], "back, a row a page");
    let first = ok(get(s.port, &format!("/api/agents/{lead}/output?limit=1&before={}", output_oldest(&s, &user, lead)), &user));
    assert!(first["items"].as_array().unwrap()[..] == all[..1] && first.get("older").is_none(), "the first row, nothing before it: {first}");
    let mut at = first["upto"].as_str().unwrap().to_string();
    let mut forward = Vec::new();
    loop {
        let p = ok(get(s.port, &format!("/api/agents/{lead}/output?limit=2&after={at}"), &user));
        forward.extend(p["items"].as_array().unwrap().iter().cloned());
        assert!(p.get("older").is_none(), "{p}");
        match p["newer"].as_str() {
            Some(n) => at = n.to_string(),
            None => break,
        }
    }
    assert_eq!(forward[..all.len() - 1], all[1..], "forward from the oldest page, two rows a page: the rows after it");
    // Asked with the frames: each row the harness gave a frame for carries it as text; one
    // row's frame by its `seq`.
    let raw = ok(get(s.port, &format!("/api/agents/{lead}/output?raw=1"), &user));
    let framed = raw["items"].as_array().unwrap().iter().find(|r| r["raw"].is_string() && r["kind"] != json!("frame")).cloned().unwrap_or_else(|| panic!("{raw}"));
    let one = ok(get(s.port, &format!("/api/agents/{lead}/output?row={}", framed["seq"]), &user));
    assert_eq!(one["item"], framed, "one row, its frame with it");
    assert_eq!(get(s.port, &format!("/api/agents/{lead}/output?row=999999"), &user).code(), "output.no_row");
    // A position is one this service gave, for this agent's list and this way.
    let upto = whole["upto"].as_str().unwrap();
    let older = back_first_older(&s, &user, lead);
    for (what, q) in [
        ("made up", "after=x".to_string()),
        ("the old form", "after=0123:5".to_string()),
        ("an older one read forward", format!("after={older}")),
        ("a forward one read back", format!("before={upto}")),
    ] {
        assert_eq!(get(s.port, &format!("/api/agents/{lead}/output?{q}"), &user).code(), "position.invalid", "{what}");
    }
    assert_eq!(get(s.port, &format!("/api/agents/{}/output?after={upto}", fx.worker_id.as_str()), &user).code(), "position.invalid", "another agent's position");
    for bad in [format!("after={upto}&before={older}"), "raw=yes".into(), "limit=many".into(), "row=x".into(), format!("row=1&after={upto}")] {
        assert_eq!(get(s.port, &format!("/api/agents/{lead}/output?{bad}"), &user).status, 422, "{bad}");
    }
}

/// The `before=` of the page that reaches the agent's first row, read back a row a page.
fn output_oldest(s: &Serve, token: &str, agent: &str) -> String {
    let mut path = format!("/api/agents/{agent}/output?limit=1");
    let mut last = None;
    loop {
        let p = ok(get(s.port, &path, token));
        match p["older"].as_str() {
            Some(o) => {
                last = Some(o.to_string());
                path = format!("/api/agents/{agent}/output?limit=1&before={o}");
            }
            None => return last.unwrap_or_else(|| panic!("one row only: {p}")),
        }
    }
}

/// An `older` position of the agent's output.
fn back_first_older(s: &Serve, token: &str, agent: &str) -> String {
    ok(get(s.port, &format!("/api/agents/{agent}/output?limit=1"), token))["older"].as_str().unwrap().to_string()
}

#[test]
fn an_agents_output_is_r13s_the_user_and_its_intents_teamlead() {
    let (fx, s, user) = served();
    // The worker never ran: its output is empty, with no position.
    let path = format!("/api/agents/{}/output", fx.worker_id.as_str());
    let empty = ok(get(s.port, &path, &user));
    assert!(empty["items"] == json!([]) && empty["upto"].is_string() && empty.as_object().unwrap().len() == 2, "{empty}");
    assert_eq!(ok(get(s.port, &path, &fx.teamlead))["items"], json!([]), "its teamlead");
    for (who, token) in [("the manager", &fx.manager), ("the worker itself", &fx.worker), ("a blind reviewer", &fx.blind), ("another intent's worker", &fx.other_worker), ("another intent's teamlead", &fx.other_teamlead)] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("R13")), "{who}: {}", r.body);
    }
}

/// Read each new line once, starting where the fixture settled.
fn observed() -> (Fx, Serve, String, std::sync::mpsc::Receiver<String>) {
    let fx = with_dirs();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = Serve::with_log(&fx.data, &[], Some(tx)).unwrap();
    account::prepare(&s);
    let (fx, s, user) = settled_fx(fx, s);
    rx.try_iter().for_each(drop);
    (fx, s, user, rx)
}

/// The machine sends one page at a time. Its round ends after the answer,
/// so the first round through this row must already have published its commit.
fn published(mut lines: impl Iterator<Item=String>, agent: &str, mut includes: impl FnMut(u64) -> bool) {
    let commit = format!("output committed {agent} ");
    let through = lines.find_map(|l| l.split_once(&commit)?.1.parse::<u64>().ok().filter(|n| includes(*n)))
        .expect("service ended before the commit");
    let end = format!("output round {agent} {through} ");
    let mut notice = false;
    for line in lines {
        if line.contains("output published") { notice = true; }
        if line.contains(&end) {
            assert!(notice, "no output notice for {agent} through {through}");
            return
        }
    }
    panic!("service ended before {end}");
}

/// A subsequent change on the same subscription bounds the read. A pending
/// notice can be joined with that change, but cannot arrive after it.
fn delivered(fx: &Fx, s: &Serve, user: &str, mut stream: Stream, expected: &[&str]) {
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), user, &json!({"title": "after the marker"})));
    let mut seen = BTreeSet::new();
    while !seen.contains("projects") && !expected.iter().all(|kind| seen.contains(*kind)) {
        let (_, change) = stream.next();
        seen.extend(change["kinds"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_owned()));
    }
    for &kind in expected { assert!(seen.contains(kind), "missing {kind} before the project edit: {seen:?}"); }
}

/// An agent's output that grew is a notice of its own kind (page.md 14.3), and a read after
/// the position the page held gives the new rows.
#[test]
fn an_agents_output_that_grew_reaches_the_stream_and_is_read_after_the_position_held() {
    let (fx, s, user, lines) = observed();
    let lead = fx.team.lead.id.as_str();
    let mut stream = Stream::open(s.port, &user).unwrap();
    stream.next();
    let url = format!("/api/agents/{lead}/output");
    let mut held = ok(get(s.port, &url, &user))["upto"].as_str().unwrap().to_owned();
    let marker = "one prompt after subscribing";
    ok(post(s.port, "/api/chat/post", &user, &json!({"place":format!("intent:{}",fx.team.intent),"to":"teamlead","text":marker})));
    // Identify the prompt in the source on each commit. Only read the copy
    // through the page after its notice, even if the sender has got ahead.
    let source = workriver::store::rusqlite::Connection::open_with_flags(fx.data.join("agents").join(lead).join("output.sqlite"),
        workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    published(lines.iter(), lead, |through| {
        source.query_row("SELECT EXISTS(SELECT 1 FROM event WHERE kind='prompt' AND seq<=?1 AND instr(body, ?2)>0)",
            (through, marker), |r| r.get(0)).unwrap()
    });
    delivered(&fx, &s, &user, stream, &["output"]);
    loop {
        let page = ok(get(s.port, &format!("{url}?after={held}"), &user));
        if page["items"].as_array().unwrap().iter().any(|r| r["kind"] == "prompt" && r["body"]["text"].as_str().unwrap().contains(marker)) {
            return
        }
        assert!(page.get("newer").is_some(), "missing the committed prompt: {page}");
        held = page["upto"].as_str().unwrap().to_owned();
    }
}

/// An agent's output file is read only as a regular file of its own directory, as every
/// other file a harness can write there (P2-3): a link to another agent's file, which R13
/// may refuse the reader, is not that agent's output; a pipe answers at once, holding no read.
#[test]
fn an_output_file_that_is_a_link_or_a_pipe_is_unreadable_and_answered_at_once() {
    use std::os::unix::fs::symlink;
    let (fx, s, user) = served();
    let worker = fx.worker_id.as_str();
    let dir = fx.data.join("agents").join(worker);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("output.sqlite");
    let elsewhere = fx.data.join("another-agents-output.sqlite");
    let (mut w, _) = workriver_sidecar::file::Writer::open(&elsewhere, 1).unwrap();
    let row = workriver_sidecar::file::Row { seq: 1, generation: 1, turn: 1, kind: "message".into(), at: "t".into(), body: json!({"text": "not the worker's"}), raw: None };
    w.commit(&workriver_sidecar::file::Tx { entries: vec![], rows: vec![row] }).unwrap();
    drop(w);
    let path = format!("/api/agents/{worker}/output?raw=1");
    let asked = |what: &str| {
        let (port, path, user) = (s.port, path.clone(), user.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(get(port, &path, &user)).unwrap());
        let r = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("{what}: no answer"));
        assert_eq!((r.status, r.code()), (503, "machine.read_failed".to_string()), "{what}: {}", r.body);
    };
    symlink(&elsewhere, &file).unwrap();
    asked("a link");
    std::fs::remove_file(&file).unwrap();
    let c = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    asked("a pipe");
    // The service still answers its reads: none is held by the pipe.
    ok(get(s.port, &format!("/api/agents/{}", fx.worker_id.as_str()), &user));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A look that moves an agent's line, with no record changing, reaches the page's reader as a
/// notice of `agents` (P2-1). Its sidecar killed while its folder cannot be read: the line
/// reads row 10 (lost, the looks unsure). The folder readable again, the next look finds its
/// harness running (stopped first, so that it neither reads its input's end nor takes the
/// TERM until the KILL): the first notice after it finds the line at row 9.
#[test]
fn a_look_that_moves_an_agents_line_reaches_the_reader() {
    let (fx, mut s, user) = served_up();
    let lead = fx.team.lead.id.as_str();
    let dir = fx.data.join("agents").join(lead);
    let until = Instant::now() + Duration::from_secs(60);
    let (sidecar, harness) = loop {
        let got = ok(get(s.port, &format!("/api/agents/{lead}/processes"), &user));
        let items = got["items"].as_array().unwrap();
        let listed = |car: bool| items.iter().find(|e| e["sidecar"] == json!(car)).map(ListedProcess::new);
        if let (Some(car), Some(harness)) = (listed(true), listed(false)) {
            break (car, harness);
        }
        assert!(Instant::now() < until, "its sidecar and harness never listed: {got}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let row = || ok(get(s.pair.port, &format!("/api/agents/{lead}"), &user))["agent"]["situation"]["row"].clone();
    let mut stream = Stream::open(s.port, &user).ok().unwrap();
    stream.next();
    let (harness, _) = s.stopped.insert((harness, dir.clone()));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(harness.signal(libc::SIGSTOP).unwrap());
    assert!(sidecar.signal(libc::SIGKILL).unwrap());
    while row() != json!("lost") {
        assert!(Instant::now() < until, "never lost: row {}", row());
        std::thread::sleep(Duration::from_millis(100));
    }
    drain(&mut stream, Duration::from_millis(1000));
    assert_eq!(row(), json!("lost"), "the looks stay unsure while its folder cannot be read");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    loop {
        if drain(&mut stream, Duration::from_millis(100)).iter().any(|n| n["kinds"].as_array().unwrap().contains(&json!("agents"))) {
            break;
        }
        assert!(Instant::now() < until, "no notice of the look; row {}", row());
    }
    assert_eq!(row(), json!("harness_runs"), "the notice is the look's");
}

/// Every key `background` of `v`, at any depth.
fn backgrounds(v: &Value) -> Vec<&Value> {
    match v {
        Value::Object(m) => m.iter().flat_map(|(k, v)| (k == "background").then_some(v).into_iter().chain(backgrounds(v))).collect(),
        Value::Array(a) => a.iter().flat_map(backgrounds).collect(),
        _ => Vec::new(),
    }
}

/// What an idle agent's harness runs in the background is the user's to read (R12), in each
/// answer that carries the agent, and no other caller's; it is no part of the output (R13).
#[test]
fn an_idle_agents_background_commands_are_the_users_alone() {
    use workriver::access::Who;
    let (fx, s, user) = served_up();
    let (p, i, lead) = (fx.w.project.as_str(), fx.team.intent.as_str(), fx.team.lead.id.as_str());
    let until = Instant::now() + Duration::from_secs(60);
    ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "to": "teamlead", "text": "run it in the background"})));
    while backgrounds(&agent_row(&s, &user, lead)).is_empty() {
        assert!(Instant::now() < until, "never shown: {}", agent_row(&s, &user, lead));
        std::thread::sleep(Duration::from_millis(50));
    }
    let said = json!({"text": "Wait five seconds", "count": 1});
    let carry = [format!("/api/agents/{lead}"), format!("/api/agents?project={p}&intent={i}&state=live"), format!("/api/agents?project={p}&state=live")];
    for who in [Who::User, Who::Manager, Who::Teamlead, Who::Worker, Who::BlindWorker, Who::Sidecar, Who::Workriver] {
        let token = match who {
            Who::User => &user,
            Who::Manager => &fx.manager,
            Who::Teamlead => &fx.teamlead,
            Who::Worker => &fx.worker,
            Who::BlindWorker => &fx.blind,
            // Neither asks the API: a sidecar speaks on its own connection, workriver calls no route.
            Who::Sidecar | Who::Workriver => continue,
        };
        for path in &carry {
            let a = get(s.port, path, token);
            if who == Who::User {
                assert_eq!(backgrounds(&ok(a)), [&said], "{path}");
            } else if a.status == 200 {
                assert!(backgrounds(&a.json()).is_empty(), "{who} {path}: {}", a.body);
            }
        }
    }
    assert_eq!(get(s.port, &carry[0], &fx.teamlead).status, 200, "its own row is the teamlead's to read");
    // A command of the teamlead's that answers with the agent, and the output.
    let started = ok(post(s.port, &format!("/api/intents/{i}/agents"), &fx.teamlead, &json!({"name": "second", "harness": "claude"})));
    assert!(started["agent"].is_object() && backgrounds(&started).is_empty(), "{started}");
    let output = ok(get(s.port, &format!("/api/agents/{lead}/output"), &user));
    assert!(!output["items"].as_array().unwrap().is_empty() && backgrounds(&output).is_empty(), "{output}");
    // Out of quota, the line says that alone.
    ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "to": "teamlead", "text": "no quota"})));
    loop {
        let a = agent_row(&s, &user, lead);
        if !a["unusable_reason"].is_null() && a["state"] == "idle" {
            assert!(backgrounds(&a).is_empty(), "{a}");
            break;
        }
        assert!(Instant::now() < until, "never out of quota: {a}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

// --- A4: what waits for an agent (R24 widened) ---

/// The first team's setup messages were handled before its teamlead failed to restart.
/// X10 leaves that launch stopped until the user asks for another. Its workers have
/// already stopped too, so the daemon has no new deaths to report to the teamlead.
fn stopped_teamlead() -> Fx {
    use workriver::{agents, delivery};
    Fx::with(|w, team, _| {
        let n = &w.n;
        let lead = &team.lead.id;
        let things = agents::AgentThings { b: n.b };
        let notices = delivery::ChatNotices { b: n.b, chat: n.chat, facts: n.access, things: &things };
        let deliveries = delivery::Deliveries { b: n.b, chat: n.chat, things: &things, notices: &notices, facts: n.access };
        // Settle the manager's mail as well: a failed handoff to it sends a notice back.
        for recipient in [&team.lead, &w.manager] {
            for given in n.b.read(|v| deliveries.given(v, &recipient.id)).unwrap() {
                let done = delivery::Statement { id: given.id, state: delivery::State::Effect, reason: None, generation: Some(recipient.generation), turn: Some(1) };
                n.b.write(|u| deliveries.stated(u, &recipient.id, &done)).unwrap();
            }
        }
        for member in n.b.read(|v| agents::facts_of(n.b, v, &team.intent)).unwrap() {
            n.set_life(&member.agent.id, "stopped", false);
        }
        let why = "the teamlead could not start";
        n.put_row(&agents::Agent { start_error: Some(why.into()), ..n.row_of(lead) });
        w.launched(&team.intent, Err(why));
    })
}

#[test]
fn what_waits_for_an_agent_is_listed_in_its_sidecars_order_for_the_user_alone() {
    let (fx, s, user) = serve_fx(stopped_teamlead());
    let (i, lead) = (fx.team.intent.as_str(), fx.team.lead.id.as_str());
    // Start with an empty queue and no consumer for it. Written worker, manager, user.
    let before = agent_row(&s, &user, lead);
    assert_eq!(before["state"], json!("stopped"), "a running teamlead can consume the queue: {before}");
    assert_eq!(before["waits"], json!({"held": null, "waiting": 0}), "{}", ok(get(s.port, &format!("/api/agents/{lead}/waiting"), &user)));
    let to_lead = |token: &str, text: &str| ok(post(s.port, "/api/chat/post", token, &json!({"place": format!("intent:{i}"), "to": "teamlead", "text": text})))["message"]["id"].as_str().unwrap().to_string();
    let worker = to_lead(&fx.worker, "a worker's\nsecond line");
    let manager = to_lead(&fx.manager, "the manager's");
    let mine = to_lead(&user, "the user's");
    let path = format!("/api/agents/{lead}/waiting");
    let list = ok(get(s.port, &path, &user))["items"].clone();
    // R4: the order number (the user 1000, a manager 2000, a worker 4000), then the written one.
    let seen: Vec<(Value, Value, Value, Value)> = list.as_array().unwrap().iter().map(|r| (r["id"].clone(), r["kind"].clone(), r["sender"].clone(), r["first_line"].clone())).collect();
    assert_eq!(
        seen,
        vec![
            (json!(mine), json!("message"), json!("human"), json!("the user's")),
            (json!(manager), json!("message"), json!(fx.w.manager.id.as_str()), json!("the manager's")),
            (json!(worker), json!("message"), json!(fx.worker_id.as_str()), json!("a worker's")),
        ],
        "{list}"
    );
    assert!(list.as_array().unwrap().iter().all(|r| r["state"] == json!("waiting") && r["created_at"].is_string() && r["message"] == r["id"] && r.get("place").is_none()), "{list}");
    // "Take back" by the rule of a message's state (said's): the user's own waiting message
    // offers it, and says "asked" once asked; another's has none.
    let take_back = |list: &Value| list.as_array().unwrap().iter().map(|r| r["take_back"].clone()).collect::<Vec<_>>();
    assert_eq!(take_back(&list), vec![json!("offered"), Value::Null, Value::Null], "{list}");
    ok(post(s.port, &format!("/api/messages/{mine}/take-back"), &user, &json!({})));
    assert_eq!(take_back(&ok(get(s.port, &path, &user))["items"]), vec![json!("asked"), Value::Null, Value::Null]);
    let a = ok(get(s.port, &format!("/api/agents/{lead}"), &user))["agent"].clone();
    assert_eq!(a["waits"], json!({"held": null, "waiting": 3}), "{a}");
    // R24 widened is the user's: the list refused, the part absent, for every agent.
    for (who, token) in [("the manager", &fx.manager), ("the teamlead itself", &fx.teamlead), ("its worker", &fx.worker)] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("R24")), "{who}: {}", r.body);
        assert!(ok(get(s.port, &format!("/api/agents/{lead}"), token))["agent"].get("waits").is_none(), "{who}");
    }
    for (who, token) in [("a blind reviewer", &fx.blind), ("another intent's worker", &fx.other_worker)] {
        assert_eq!(get(s.port, &path, token).status, 403, "{who}");
    }
}

#[test]
fn an_agent_held_at_an_unconfirmed_message_says_since_when_and_how_many_wait_behind_it() {
    let (fx, s, user) = served_up();
    let (i, lead) = (fx.team.intent.as_str(), fx.team.lead.id.as_str());
    let to_lead = |text: &str| ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "to": "teamlead", "text": text})))["message"]["id"].as_str().unwrap().to_string();
    let until = Instant::now() + Duration::from_secs(60);
    // The harness reads a silent prompt without producing evidence.
    let held = to_lead("say nothing silent");
    let behind = to_lead("then this reply");
    let waits = loop {
        let a = agent_row(&s, &user, lead);
        assert!(a["start_error"].is_null() && a["state"] != "stopped" && a["state"] != "closed", "{a}");
        if !a["waits"]["held"].is_null() { break a["waits"].clone() }
        assert!(Instant::now() < until, "unexpected queue: {a}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!((waits["held"]["message"].clone(), waits["waiting"].clone()), (json!(held), json!(1)), "{waits}");
    assert!(waits["held"]["since"].is_string(), "{waits}");
    let list = ok(get(s.port, &format!("/api/agents/{lead}/waiting"), &user))["items"].clone();
    assert_eq!((list[0]["id"].clone(), list[0]["state"].clone(), list[1]["id"].clone(), list[1]["state"].clone()), (json!(held), json!("begun"), json!(behind), json!("waiting")), "{list}");
}

// --- A4: an agent's line by 5.3's table; what its close left is R19's ---

#[test]
fn an_agents_line_is_its_row_of_the_table_and_what_its_closes_left_is_r19s() {
    let (fx, s, user) = served();
    let w = fx.worker_id.as_str();
    let set = |sql: &str| assert_eq!(store(&fx).execute(sql, [w]).unwrap(), 1, "{sql}");
    // The sweep before this start left two running: its outcome, of no close of this start.
    let left = r#"{"ended":[],"alive":[{"pid":4243,"start":"1","marker":"m"}],"unverifiable":[{"pid":4244,"start":"2","marker":"m"}]}"#;
    set(&format!("UPDATE agent SET state = 'idle', close_outcome = '{left}', closed_generation = NULL WHERE id = ?1"));
    let read = |token: &str| agent_as(&s, &fx.worker_id, token).unwrap();
    for (who, token) in [("the user", user.as_str()), ("the teamlead of its intent", fx.teamlead.as_str())] {
        let a = read(token);
        assert_eq!((a["situation"].clone(), a["leftovers"].clone()), (json!({"row": "idle"}), json!(2)), "{who}: {a}");
    }
    let a = read(&fx.manager);
    assert_eq!((a["situation"].clone(), a.get("leftovers")), (json!({"row": "idle"}), None), "the manager: R12 alone: {a}");
    // Closed, its own close's outcome listing them: row 5 for R19, row 6 for anyone else.
    set("UPDATE agent SET state = 'closed', closed_generation = generation WHERE id = ?1");
    for (who, token) in [("the user", user.as_str()), ("the teamlead of its intent", fx.teamlead.as_str())] {
        let a = read(token);
        assert_eq!((a["situation"].clone(), a["leftovers"].clone()), (json!({"row": "closed_running", "running": 2}), json!(0)), "{who}: {a}");
    }
    let a = read(&fx.manager);
    assert_eq!(a["situation"], json!({"row": "closed", "by": {"kind": "workriver"}}), "the manager: {a}");
    assert!(!a.to_string().contains("4243"), "{a}");
    // The list says the same, by the same rows.
    let (p, i) = (fx.w.project.as_str(), fx.team.intent.as_str());
    let listed = |token: &str| ok(get(s.port, &format!("/api/agents?project={p}&intent={i}&state=closed"), token))["items"].as_array().unwrap().iter().find(|a| a["id"] == json!(w)).cloned().expect("listed");
    assert_eq!(listed(&user)["situation"], json!({"row": "closed_running", "running": 2}));
    assert_eq!(listed(&fx.manager)["situation"], json!({"row": "closed", "by": {"kind": "workriver"}}));
}

// --- A4: an agent's and a machine's processes, output files and sweeps not final ---

#[test]
fn an_unknown_owner_marks_every_list_but_only_the_user_reads_why_on_the_machine() {
    let t = node::daemon::T::new();
    let w = &t.k.w;
    *t.m.processes.lock().unwrap() = Some(workriver::agents::Seen {
        boot: "b".into(), procs: vec![], dirs: vec![], incomplete: vec!["environment unreadable".into()], owners: vec![None], git: None,
    });
    for (caller, user) in [(&w.user, true), (&t.crew.team.tl, false)] {
        for id in [&t.crew.x.id, &t.crew.y.id] {
            let agent = views::machine::of_agent(&t.ag(), caller, id).unwrap();
            assert!(!agent.complete, "{id}");
            assert_eq!(agent.incomplete, user.then(Vec::new));
        }
        let machine = views::machine::of_machine(&t.ag(), caller, &w.here.me).unwrap();
        assert!(!machine.listing.complete);
        assert_eq!(machine.listing.incomplete, user.then(|| vec!["environment unreadable".into()]));
        assert_eq!(machine.incomplete_by_agent, user.then(Default::default));
    }
}

#[test]
fn failures_of_stopped_and_closed_agents_go_with_the_leftovers() {
    let t = node::daemon::T::new();
    let w = &t.k.w;
    *t.m.processes.lock().unwrap() = Some(workriver::agents::Seen {
        boot: "b".into(), procs: vec![], dirs: vec![], incomplete: vec!["lock held".into()], owners: vec![Some(t.x())], git: None,
    });
    let other = w.team("other");
    for state in ["stopped", "closed"] {
        w.n.set_life(&t.x(), state, true);
        let machine = views::machine::of_machine(&t.ag(), &w.user, &w.here.me).unwrap();
        assert!(!machine.listing.complete);
        assert_eq!(machine.listing.incomplete.unwrap(), ["lock held"], "{state}");
        assert!(machine.incomplete_by_agent.unwrap().is_empty());
        let own = views::machine::of_agent(&t.ag(), &w.user, &t.x()).unwrap();
        assert!(!own.complete, "{state}");
        assert_eq!(own.incomplete.unwrap(), ["lock held"], "{state}");
        let own = views::machine::of_agent(&t.ag(), &t.crew.team.tl, &t.x()).unwrap();
        assert!(!own.complete, "{state}");
        assert!(own.incomplete.is_none(), "{state}");
        for (reader, complete) in [(&t.crew.team.tl, false), (&other.tl, true)] {
            let read = views::machine::of_machine(&t.ag(), reader, &w.here.me).unwrap();
            assert_eq!(read.listing.complete, complete, "{state}");
            assert!(read.listing.incomplete.is_none() && read.incomplete_by_agent.is_none() && read.names.is_empty());
        }
    }
}

#[test]
fn processes_are_incomplete_only_for_the_agent_whose_record_is_unreadable() {
    let (fx, s, user) = served_up();
    let lead = fx.team.lead.id.as_str();
    let file = fx.data.join("agents").join(lead).join("launch.json");
    let mode = std::fs::metadata(&file).unwrap().permissions();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0)).unwrap();
    let read = |agent: &str| ok(get(s.port, &format!("/api/agents/{agent}/processes"), &user));
    let affected = read(lead);
    let other = read(fx.other.lead.id.as_str());
    let path = format!("/api/machines/{}/processes", fx.w.here.me);
    let machine = ok(get(s.port, &path, &user));
    let ours = ok(get(s.port, &path, &fx.teamlead));
    let theirs = ok(get(s.port, &path, &fx.other_teamlead));
    std::fs::set_permissions(&file, mode).unwrap();
    assert_eq!(affected["complete"], false, "{affected}");
    assert!(affected["incomplete"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains(lead)), "{affected}");
    assert_eq!(other["complete"], true, "{other}");
    assert_eq!(other["incomplete"], json!([]), "{other}");
    assert_eq!(machine["complete"], false, "{machine}");
    assert!(machine["incomplete_by_agent"][lead].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains(lead)), "{machine}");
    assert!(!machine["incomplete"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains(lead)), "{machine}");
    assert_eq!(ours["complete"], false, "{ours}");
    assert!(ours.get("incomplete").is_none() && ours.get("incomplete_by_agent").is_none(), "{ours}");
    assert_eq!(theirs["complete"], true, "{theirs}");
    assert!(theirs.get("incomplete").is_none() && theirs.get("incomplete_by_agent").is_none() && !theirs.to_string().contains(lead), "{theirs}");
}

#[test]
fn processes_are_read_from_this_machine_by_r19_with_output_files_by_r13_and_open_sweeps_by_r24() {
    let (fx, s, user) = served_up();
    let (lead, me) = (fx.team.lead.id.as_str(), fx.w.here.me.as_str());
    let until = Instant::now() + Duration::from_secs(60);
    let mine = loop {
        let got = ok(get(s.port, &format!("/api/agents/{lead}/processes"), &user));
        if got["items"].as_array().unwrap().iter().any(|e| e["sidecar"] == json!(true)) {
            break got;
        }
        assert!(Instant::now() < until, "its sidecar never listed: {got}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let items = mine["items"].as_array().unwrap();
    assert!(items.iter().all(|e| e["agent"] == json!(lead) && e["listed"] == json!("generation") && e["pid"].is_u64()), "{mine}");
    assert!(mine["incomplete"].is_array() && mine["complete"].is_boolean(), "{mine}");
    // R19: the user; a teamlead, of its intent's agents (itself too).
    assert_eq!(ok(get(s.port, &format!("/api/agents/{lead}/processes"), &fx.teamlead))["items"].as_array().unwrap().len() >= 1, true);
    for (who, token, row) in [("the manager", &fx.manager, "R19"), ("its worker", &fx.worker, "R19"), ("another intent's teamlead", &fx.other_teamlead, "R12")] {
        let r = get(s.port, &format!("/api/agents/{lead}/processes"), token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{who}: {}", r.body);
    }
    // A sweep not final: written as W30 writes it, read before any pass asks for it.
    let order = json!([{"machine":me, "pid": 4245, "start": 1, "boot": "b", "found": "record", "agent": lead, "sidecar": false, "fence": 1, "command": "codex", "listed": "harness_left"}]);
    let sweep = workriver::ids::InputId::new();
    store(&fx)
        .execute(
            "INSERT INTO sweep (id, created_at, updated_at, machine_id, no, processes, progress) VALUES (?1, '2026-12-10T00:00:00.000Z', '2026-12-10T00:00:00.000Z', ?2, (SELECT coalesce(max(no), 0) + 1 FROM sweep), ?3, 'accepted')",
            [sweep.as_str(), me, &order.to_string()],
        )
        .unwrap();
    let path = format!("/api/machines/{me}/processes");
    let all = ok(get(s.port, &path, &user));
    assert!(all["items"].as_array().unwrap().iter().any(|e| e["agent"] == json!(lead) && e["sidecar"] == json!(true)), "{all}");
    let files = all["files"].as_array().unwrap();
    let size = |a: &str| files.iter().find(|f| f["agent"] == json!(a)).map(|f| f["size"].as_u64().unwrap());
    assert!(size(lead).is_some_and(|n| n > 0), "the teamlead's output file: {all}");
    assert_eq!(all["total"].as_u64().unwrap(), files.iter().map(|f| f["size"].as_u64().unwrap()).sum::<u64>());
    let sweeps = all["sweeps"].as_array().unwrap();
    assert!(sweeps.iter().any(|w| w["id"] == json!(sweep.as_str()) && w["progress"] == json!("accepted") && w["processes"] == order), "{all}");
    // Each agent the answer lists, by the name its row has (read in the same read, R12); a
    // leftover's marker may name an agent that is not there, which has none.
    let name = |a: &str| ok(get(s.port, &format!("/api/agents/{a}"), &user))["agent"]["name"].clone();
    let named = |got: &Value| -> BTreeSet<String> { got["items"].as_array().unwrap().iter().chain(got["files"].as_array().unwrap()).map(|x| x["agent"].as_str().unwrap().to_string()).collect() };
    assert_eq!(all["names"][lead], name(lead), "{all}");
    assert!(keys(&all["names"]).is_subset(&named(&all)), "{all}");
    // A teamlead: its intent's agents' processes, its workers' files (R13), no sweeps (R24).
    let theirs = ok(get(s.port, &path, &fx.teamlead));
    let intent_agents = [lead, fx.worker_id.as_str()];
    assert!(theirs["items"].as_array().unwrap().iter().all(|e| intent_agents.contains(&e["agent"].as_str().unwrap())), "{theirs}");
    assert!(theirs["files"].as_array().unwrap().iter().all(|f| f["agent"] == json!(fx.worker_id.as_str())), "{theirs}");
    assert!(theirs.get("sweeps").is_none(), "{theirs}");
    assert!(!keys(&theirs["names"]).is_empty() && keys(&theirs["names"]).iter().all(|a| intent_agents.contains(&a.as_str())), "only the agents it lists: {theirs}");
    for (who, token, row) in [("the manager", &fx.manager, "R19"), ("a worker", &fx.worker, "R19"), ("a blind reviewer", &fx.blind, "R3")] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{who}: {}", r.body);
    }
    // A known id with no row is the user's alone, including its effect on completeness.
    let stranger = workriver::ids::AgentId::new();
    let dir = fx.data.join("agents").join(stranger.as_str());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("launch.json"), "{}").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("launch.json"), std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    let all = ok(get(s.port, &path, &user));
    assert_eq!(all["complete"], json!(false), "{all}");
    assert!(all["incomplete"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().contains(stranger.as_str())), "{all}");
    let reads = [ok(get(s.port, &path, &fx.teamlead)), ok(get(s.port, &format!("/api/agents/{lead}/processes"), &fx.teamlead))];
    std::fs::remove_dir_all(&dir).unwrap();
    for got in reads {
        assert_eq!(got["complete"], true, "{got}");
        assert!(got.get("incomplete").is_none() && got.get("incomplete_by_agent").is_none() && !got.to_string().contains(stranger.as_str()), "{got}");
    }
    // Another machine is read on it (N5); one that is not there is not found.
    let other = "0193a000-0000-7000-8000-0000000000fe";
    ok(post(s.port, "/api/machines", &user, &json!({"id": other, "name": "far"})));
    let r = get(s.port, &format!("/api/machines/{other}/processes"), &user);
    assert_eq!((r.status, r.code().as_str(), r.json()["refused"]["params"]["machine"].clone()), (422, "machine.not_connected", json!(other)), "{}", r.body);
    assert_eq!(get(s.port, "/api/machines/0193a000-0000-7000-8000-0000000000ff/processes", &user).status, 404);
}

// --- A4: an approval's whole request (R11) ---

/// Subscribe before asking: the approval and its output may arrive in either order.
fn ask_and_read(fx: &Fx, s: &Serve, user: &str, lines: std::sync::mpsc::Receiver<String>, text: &str) -> (String, u32, i64, Value) {
    let mut stream = Stream::open(s.port, user).unwrap();
    stream.next();
    ok(post(s.port, "/api/chat/post", user, &json!({"place":format!("intent:{}",fx.team.intent),"to":"teamlead","text":text})));
    // In this fixture the approval is the only inputs write after the post.
    // The observer is registered after the stream's own inputs listener.
    let mut lines = lines.into_iter();
    let mut earlier = Vec::new();
    loop {
        let line = lines.next().expect("services ended before the approval");
        if line.contains("inputs handled") { break }
        if line.contains("output ") { earlier.push(line); }
    }
    let lead = fx.team.lead.id.as_str();
    let (id, generation, seq): (String, u32, i64) = store(fx).query_row(
        "SELECT id, generation, request FROM approval WHERE agent_id = ?1", [lead],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    let row = u64::try_from(seq).unwrap();
    published(earlier.into_iter().chain(lines), lead, |through| through >= row);
    delivered(fx, s, user, stream, &["inputs", "output"]);
    let whole = ok(get(s.port, &format!("/api/approvals/{id}/request"), user));
    (id, generation, seq, whole)
}

#[test]
fn an_approvals_whole_request_is_read_from_the_copy_by_the_user_alone() {
    let (fx, s, user, lines) = observed();
    let (id, generation, seq, whole) = ask_and_read(&fx, &s, &user, lines, "may I ask");
    let path = format!("/api/approvals/{id}/request");
    let got = whole["request"].clone();
    assert_eq!((got["approval"].clone(), got["seq"].clone(), got["generation"].clone()), (json!(id), json!(seq), json!(generation)), "{got}");
    assert!(got["body"].is_object() && got["at"].is_string(), "the row's body whole: {got}");
    assert!(whole.get("item").is_none(), "a command's request has no item part: {whole}");
    // R11: the user's; R10's readers are refused it by its row.
    for (who, token, row) in [("the manager", &fx.manager, "R11"), ("the teamlead that raised it", &fx.teamlead, "R11"), ("another intent's worker", &fx.other_worker, "R10")] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{who}: {}", r.body);
    }
    assert_eq!(get(s.port, &format!("/api/approvals/{}/request", workriver::ids::ApprovalId::new()), &user).status, 404);
}

/// A file request's R11 carries the change it asks for: its item's `tool` row, whole, found by
/// the item the request names (sidecar.md 5.5; page.md 8.3). With no row of that item in the
/// agent's file, `item` is null (the card says the change is not recorded yet and reads again
/// at the output's notice). The fake harness asks as the Codex adapter writes a file request.
/// Red: no item part; another row; a guess when the row is not there.
#[test]
fn a_file_request_is_read_with_the_change_it_asks_for() {
    let (fx, s, user, lines) = observed();
    let (id, _, _, got) = ask_and_read(&fx, &s, &user, lines, "please ask_file");
    let path = format!("/api/approvals/{id}/request");
    let (request, item) = (&got["request"], &got["item"]);
    assert_eq!((request["body"]["kind"].as_str(), request["body"]["item"].as_str()), (Some("file"), Some("call_file")), "{got}");
    assert_eq!((item["body"]["item"].as_str(), item["body"]["tool"].as_str(), item["generation"].clone()), (Some("call_file"), Some("file"), request["generation"].clone()), "{got}");
    assert_eq!(item["body"]["diff"].as_str(), Some("--- /dev/null\n+++ b/approved.txt\n@@ -0,0 +1,1 @@\n+approved\n"), "{got}");
    assert!(item["seq"].as_u64().unwrap() < request["seq"].as_u64().unwrap() && item["at"].is_string(), "{got}");
    // R11 stays the user's: the readers of the approval are refused the whole of it.
    for (who, token) in [("the manager", &fx.manager), ("the teamlead that raised it", &fx.teamlead)] {
        assert_eq!(get(s.port, &path, token).status, 403, "{who}");
    }
}

/// A request says where what it asks for runs when its harness's frame says it: the adapter's
/// `cwd`, carried by the sidecar's frame into the approval row and read as the rest of the
/// request (R10: its readers, the user, its project's manager, the agent that raised it). The
/// fake harness asks as the Codex adapter writes a command and a file request (a file's frame
/// names none). Red: the field lost on the way; a directory where the harness said none.
#[test]
fn a_request_says_where_it_runs_as_its_harness_said_it() {
    let (fx, s, user) = served_up();
    let (i, lead) = (fx.team.intent.as_str(), fx.team.lead.id.as_str());
    for (ask, kind, cwd) in [("ask_command", "command", json!("/work")), ("ask_file", "file", Value::Null)] {
        ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "to": "teamlead", "text": format!("please {ask}")})));
        let until = Instant::now() + Duration::from_secs(60);
        let id = loop {
            if let Ok(id) = store(&fx).query_row("SELECT id FROM approval WHERE agent_id = ?1 AND kind = ?2", [lead, kind], |r| r.get::<_, String>(0)) {
                break id;
            }
            assert!(Instant::now() < until, "the teamlead never asked {kind}");
            std::thread::sleep(Duration::from_millis(100));
        };
        for (who, token) in [("the user", &user), ("the manager", &fx.manager), ("the teamlead that raised it", &fx.teamlead)] {
            let a = ok(get(s.port, &format!("/api/approvals/{id}"), token));
            assert_eq!(a["approval"]["cwd"], cwd, "{kind}, {who}: {a}");
            assert!(a["approval"].as_object().unwrap().contains_key("cwd"), "{kind}, {who}: {a}");
        }
        // Answered, so the teamlead goes on to the next message.
        ok(post(s.port, &format!("/api/approvals/{id}/answer"), &user, &json!({"option": "accept"})));
        let until = Instant::now() + Duration::from_secs(60);
        while ok(get(s.port, &format!("/api/approvals/{id}"), &user))["approval"]["state"] != json!("settled") {
            assert!(Instant::now() < until, "{kind} never settled");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

// --- A4: a machine's load (R20) ---

#[test]
fn this_machines_load_of_the_last_hour_is_the_users_and_a_managers() {
    let (fx, s, user) = served();
    let path = format!("/api/machines/{}/load", fx.w.here.me.as_str());
    let until = Instant::now() + Duration::from_secs(30);
    let load = loop {
        let got = ok(get(s.port, &path, &user));
        if !got["samples"].as_array().unwrap().is_empty() {
            break got;
        }
        assert!(Instant::now() < until, "no sample: {got}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let first = &load["samples"][0];
    assert!(first["at"].is_i64() && first["mem_total"].as_u64().unwrap() > 0 && first["disks"].is_array(), "{load}");
    assert_eq!((load["step_seconds"].clone(), load["error"].clone()), (json!(5), Value::Null), "{load}");
    assert_eq!(ok(get(s.port, &path, &fx.manager))["step_seconds"], json!(5), "R20: a manager");
    for (who, token, row) in [("a teamlead", &fx.teamlead, "R20"), ("a worker", &fx.worker, "R20"), ("a blind reviewer", &fx.blind, "R3")] {
        let r = get(s.port, &path, token);
        assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!(row)), "{who}: {}", r.body);
    }
    let other = "0193a000-0000-7000-8000-0000000000fe";
    ok(post(s.port, "/api/machines", &user, &json!({"id": other, "name": "far"})));
    assert_eq!(get(s.port, &format!("/api/machines/{other}/load"), &user).code(), "machine.not_connected");
}

// --- files (A5b) ---

/// The start removes the bytes no row names (page.md 21.2: a post refused or lost), before
/// it listens: a file of a post that was never written, and a temporary file a stop left.
#[test]
fn the_start_removes_the_attachments_no_row_names() {
    let fx = Fx::new();
    let dir = workriver::files::dir(&fx.data);
    let lost = workriver::files::store(&dir, b"a post refused").unwrap();
    std::fs::write(dir.join(".tmpLeft1"), b"half").unwrap();
    let (_fx, s, _user) = serve_fx(fx);
    assert!(!dir.join(lost.sha256()).exists(), "{}", s.log());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

/// One request with `body` as it is, of type `content_type`, as a page's script sends it.
fn send(port: u16, path: &str, token: &str, content_type: &str, body: &[u8]) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let head = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    s.write_all(&[head.as_bytes(), body].concat()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    parse(&raw)
}

const BOUNDARY: &str = "wrPartBoundary7MA4YWxk";

/// A post with files as the page sends it (page.md 14.2): the part `post`, then a part
/// `file` per file.
fn multipart(post: Option<&Value>, files: &[(&str, &[u8])]) -> Vec<u8> {
    multipart_of("post", post, files)
}

/// The same with the JSON's part named `of`: a gate's is `answer`.
fn multipart_of(of: &str, post: Option<&Value>, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = Vec::new();
    if let Some(p) = post {
        write!(b, "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{of}\"\r\nContent-Type: application/json\r\n\r\n{p}\r\n").unwrap();
    }
    for (name, bytes) in files {
        write!(b, "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/x-claimed-by-the-browser\r\n\r\n").unwrap();
        b.extend_from_slice(bytes);
        b.extend_from_slice(b"\r\n");
    }
    write!(b, "--{BOUNDARY}--\r\n").unwrap();
    b
}

fn post_files(port: u16, token: &str, post: &Value, files: &[(&str, &[u8])]) -> Answer {
    send(port, "/api/chat/post", token, &format!("multipart/form-data; boundary={BOUNDARY}"), &multipart(Some(post), files))
}

fn answer_with_files(port: u16, token: &str, gate: &str, answer: &Value, files: &[(&str, &[u8])]) -> Answer {
    send(port, &format!("/api/tasks/{gate}/answer"), token, &format!("multipart/form-data; boundary={BOUNDARY}"), &multipart_of("answer", Some(answer), files))
}

/// W26 with files (W32): the note and the files are the message's that tells the teamlead, in
/// one unit with the answer; R16 lets read them whoever reads that message; the task's own read
/// gives them with the answer and with what became of the message.
#[test]
fn a_gates_answer_carries_a_note_and_files_the_teamlead_reads() {
    let (fx, s, user) = served_up();
    let gate = fx.gate.as_str();
    let r = answer_with_files(s.port, &fx.teamlead, gate, &json!({"result": "done"}), &[("a.png", b"a teamlead's own bytes")]);
    assert_eq!((r.status, r.json()["refused"]["params"]["row"].clone()), (403, json!("W26")), "{}", r.body);
    assert_eq!(files_on_disk(&fx), BTreeSet::new(), "no byte is stored of a caller who may not answer");
    let got = ok(answer_with_files(s.port, &user, gate, &json!({"result": "done", "text": "works in Safari"}), &[("shot.png", b"PNG-ish bytes"), ("run.log", b"log")]));
    assert_eq!((got["answer"]["result"].clone(), got["answer"]["text"].clone(), got["answer"]["progress"].clone()), (json!("done"), json!("works in Safari"), json!("confirmed")), "{got}");
    let whole = ok(get(s.port, &format!("/api/tasks/{gate}"), &user))["task"].clone();
    let a = &whole["answers"][0];
    assert_eq!(a["files"].as_array().unwrap().iter().map(|f| (f["name"].clone(), f["size"].clone())).collect::<Vec<_>>(), [(json!("shot.png"), json!(13)), (json!("run.log"), json!(3))], "{a}");
    assert_eq!(a["files"][0]["mime"], json!("image/png"));
    assert_eq!(a["said"]["kind"], json!("message"), "{a}");
    assert!(a["at"].is_string(), "{a}");
    let (text, message): (String, String) = store(&fx).query_row("SELECT m.text, m.id FROM message m JOIN gate_answer g ON g.message_id = m.id WHERE g.task_id = ?1", [gate], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(text, "The user answered the gate: done.\n\nworks in Safari");
    assert_eq!(rows_of(&fx, &message).len(), 2);
    let shot = format!("/api/attachments/{}", a["files"][0]["id"].as_str().unwrap());
    assert_eq!(get(s.port, &shot, &fx.teamlead).body, "PNG-ish bytes");
    assert_ne!(get(s.port, &shot, &fx.other_worker).status, 200, "a worker of another intent");
    // Refused: a receipt, with no message and so no file of it.
    let again = ok(answer_with_files(s.port, &user, gate, &json!({"result": "problem", "text": "no"}), &[("late.png", b"late")]));
    assert_eq!(again["answer"]["reason"], json!("already_answered"), "{again}");
    assert_eq!(files_on_disk(&fx).len(), 2, "no byte is stored of an answer the gate no longer takes");
    let last = ok(get(s.port, &format!("/api/tasks/{gate}"), &user))["task"]["answers"][1].clone();
    assert!(last.get("files").is_none() && last.get("said").is_none(), "{last}");
}

/// A file for `--findings`: each finding a level and a problem.
fn findings_file(fx: &Fx, of: &[(&str, &str)]) -> String {
    let p = fx.data.join("findings.json");
    std::fs::write(&p, findings(of)).unwrap();
    p.to_str().unwrap().to_owned()
}

fn write_with_files(port: u16, token: &str, task: &TaskId, write: &str, json: &Value, files: &[(&str, &[u8])]) -> Answer {
    send(port, &format!("/api/tasks/{task}/{write}"), token, &format!("multipart/form-data; boundary={BOUNDARY}"), &multipart_of(write, Some(json), files))
}

/// [`served_up`], with a task the worker has started.
fn served_with_work() -> (Fx, Serve, String, TaskId) {
    let mut task = None;
    let fx = Fx::with(|w, team, (row, caller)| {
        let t = w.task(team, Kind::Implement, None);
        w.work().assign(&team.tl, &t, &row.id).unwrap();
        w.work().start_task(caller, &t).unwrap();
        task = Some(t);
    });
    let (fx, s, user) = serve_fx(fx);
    (fx, s, user, task.unwrap())
}

/// T9 and T10 with files (T20): each file is of the record it was given with, in the order
/// given, and R16 reads it by that record's own right: a worker of another intent has none by
/// its id, a blind worker those of what it wrote itself. Who may not write leaves no byte.
#[test]
fn files_of_a_delivery_a_check_and_a_finding_are_read_by_whoever_reads_the_record() {
    let (fx, s, user, task) = served_with_work();
    let check = json!({"command": "npm test", "result": "1 failed", "outcome": "failed"});
    let note = |files: &[usize]| json!({"note": "done", "files": files});
    for (who, token) in [("another intent's worker", &fx.other_worker), ("another intent's teamlead", &fx.other_teamlead), ("a blind worker", &fx.blind), ("the user", &user)] {
        assert_eq!(write_with_files(s.port, token, &task, "evidence", &check, &[("a.png", b"theirs")]).status, 403, "{who}");
        assert_eq!(write_with_files(s.port, token, &task, "deliver", &note(&[0]), &[("a.png", b"theirs")]).status, 403, "{who}");
    }
    assert_eq!(files_on_disk(&fx), BTreeSet::new(), "no byte is stored of a caller who may not write");

    let _ = ok(write_with_files(s.port, &fx.worker, &task, "evidence", &check, &[("shot.png", b"shot"), ("run.log", b"log")]));
    let _ = ok(write_with_files(s.port, &fx.worker, &task, "deliver", &note(&[0]), &[("notes.md", b"# notes")]));
    let _ = ok(write_with_files(s.port, &fx.teamlead, &fx.blind_task, "evidence", &check, &[("lead.log", b"the teamlead's")]));
    let _ = ok(post(s.port, &format!("/api/tasks/{}/start", fx.blind_task), &fx.blind, &json!({})));
    let _ = ok(write_with_files(s.port, &fx.blind, &fx.blind_task, "evidence", &check, &[("mine.log", b"the blind one's")]));
    let found = json!({"note": "read", "reviewed_sha": sha("a1"), "findings": [{"level": "p1", "text": "it breaks", "impact": "i", "places": ["a"], "files": [2, 0]}, {"level": "p2", "text": "it is slow", "impact": "i", "places": ["a"]}, {"level": "p2", "text": "and odd", "impact": "i", "places": ["a"], "files": [1]}]});
    let _ = ok(write_with_files(s.port, &fx.blind, &fx.blind_task, "deliver", &found, &[("b.txt", b"bee"), ("c.txt", b"see"), ("a.png", b"ay")]));

    let detail = |t: &TaskId, token: &str| ok(get(s.port, &format!("/api/tasks/{t}"), token))["task"].clone();
    let files = |v: &Value| v.as_array().map(|a| a.iter().map(|f| (f["name"].as_str().unwrap().to_string(), f["id"].as_str().unwrap().to_string())).collect::<Vec<_>>()).unwrap_or_default();
    let names = |v: &Value| files(v).into_iter().map(|f| f.0).collect::<Vec<_>>();
    let (work, review) = (detail(&task, &user), detail(&fx.blind_task, &user));
    assert_eq!((names(&work["evidence"][0]["files"]), names(&work["delivery_files"])), (vec!["shot.png".into(), "run.log".into()], vec!["notes.md".into()]));
    assert_eq!(review["findings"].as_array().unwrap().iter().map(|f| names(&f["files"])).collect::<Vec<_>>(), [vec!["a.png", "b.txt"], vec![], vec!["c.txt"]]);
    assert_eq!(names(&review["delivery_files"]), Vec::<String>::new());
    let own = detail(&fx.blind_task, &fx.blind);
    assert_eq!(own["evidence"].as_array().unwrap().iter().map(|e| names(&e["files"])).collect::<Vec<_>>(), [["mine.log"]], "R8: what it added itself");
    assert_eq!(own["findings"], { let mut f = review["findings"].clone(); for x in f.as_array_mut().unwrap() { x["leads_to"].take(); x.as_object_mut().unwrap().remove("leads_to"); } f }, "its own findings, with their files");

    let read = |v: &Value, token: &str| get(s.port, &format!("/api/attachments/{}", files(v)[0].1), token).status;
    let (of_work, of_note, of_lead, of_blind, of_finding) = (&work["evidence"][0]["files"], &work["delivery_files"], &review["evidence"][0]["files"], &review["evidence"][1]["files"], &review["findings"][0]["files"]);
    for (what, file, blind) in [("evidence", of_work, 403), ("a delivery", of_note, 403), ("evidence another added to its task", of_lead, 404), ("its own evidence", of_blind, 200), ("its own finding", of_finding, 200)] {
        assert_eq!([&user, &fx.manager, &fx.teamlead, &fx.worker].map(|t| read(file, t)), [200; 4], "{what}");
        assert_eq!([&fx.other_worker, &fx.other_teamlead].map(|t| read(file, t)), [403; 2], "{what}: another intent's");
        assert_eq!(read(file, &fx.blind), blind, "{what}: the blind worker");
    }
    let shot = get(s.port, &format!("/api/attachments/{}", files(of_work)[0].1), &user);
    assert_eq!((shot.body.as_str(), shot.header("content-type"), shot.header("content-security-policy")), ("shot", Some("image/png"), Some("sandbox")));
}

/// T10 with files (T20), on a task and on a finding: R16 reads each by its note's own right, a
/// blind worker those of what it added to its finding itself; the finding that caused a task is
/// read there with what was added to it. A refused note leaves no byte.
#[test]
fn files_of_a_note_are_read_by_whoever_reads_the_note() {
    let (fx, s, user, task) = served_with_work();
    let send_to = |path: String, token: &str, text: &str, files: &[(&str, &[u8])]| send(s.port, &path, token, &format!("multipart/form-data; boundary={BOUNDARY}"), &multipart_of("notes", Some(&json!({"text": text})), files));
    let on_task = |t: &TaskId| format!("/api/tasks/{t}/notes");
    let one: &[(&str, &[u8])] = &[("a.png", b"theirs")];
    // The user may (W39).
    for token in [&fx.other_worker, &fx.other_teamlead, &fx.blind] {
        assert_eq!(send_to(on_task(&task), token, "n", one).status, 403);
    }
    let nothing: &[(&str, &[u8])] = &[];
    assert_eq!(send_to(on_task(&task), &fx.worker, " ", nothing).status, 422);
    let _ = ok(post(s.port, &format!("/api/tasks/{}/start", fx.blind_task), &fx.blind, &json!({})));
    let found = json!({"note": "read", "reviewed_sha": sha("a1"), "findings": [{"level": "p2", "text": "it breaks", "impact": "i", "places": ["a"]}]});
    let f = ok(post(s.port, &format!("/api/tasks/{}/deliver", fx.blind_task), &fx.blind, &found))["findings_made"][0].as_str().unwrap().to_string();
    let on_finding = || format!("/api/findings/{f}/notes");
    for token in [&fx.worker, &fx.other_worker, &fx.other_teamlead] {
        assert_eq!(send_to(on_finding(), token, "n", one).status, 403);
    }
    for text in [" ", "\u{200b}"] {
        let empty = send_to(on_finding(), &fx.blind, text, nothing);
        assert!(empty.status == 422 && empty.body.contains("a note needs its text"), "{}", empty.body);
    }
    assert_eq!(send_to(format!("/api/findings/{}/notes", FindingId::new()), &fx.teamlead, "n", one).status, 404);
    assert_eq!(files_on_disk(&fx), BTreeSet::new(), "no byte of a refused note");

    let _ = ok(send_to(on_task(&task), &fx.worker, "of the task", &[("t.log", b"tee")]));
    // A picture alone says it, on a task and on a finding of another review.
    let alone = |v: Value, at: &str| { let n = &v["task"][at]; let n = n.as_array().unwrap().last().unwrap().clone(); (n["text"].clone(), n["by"].clone()) };
    assert_eq!(alone(ok(send_to(on_task(&task), &user, "", one)), "notes"), (json!(""), json!("user")));
    let _ = ok(send_to(on_finding(), &fx.teamlead, "the lead\u{202e}'s", &[("l.log", b"ell")]));
    let made = ok(send_to(on_finding(), &fx.blind, "its own", &[("b.log", b"bee")]));
    assert_eq!((made["finding"]["id"].as_str(), made["note_made"].is_string()), (Some(f.as_str()), true));
    let _ = ok(post(s.port, &format!("/api/findings/{f}/decide"), &fx.teamlead, &json!({"decision": "revised", "note": "with a set"})));
    let fix = ok(post(s.port, &format!("/api/intents/{}/tasks", fx.team.intent), &fx.teamlead, &json!({"kind": "implement", "title": "fix", "text": "t", "line": fx.line, "causes": [f]})))["task"]["id"].as_str().unwrap().to_string();

    let detail = |t: &str, token: &str| ok(get(s.port, &format!("/api/tasks/{t}"), token))["task"].clone();
    let texts = |v: &Value| v.as_array().map(|a| a.iter().map(|n| format!("{}: {}", n["text"].as_str().unwrap(), n["files"][0]["name"].as_str().unwrap())).collect::<Vec<_>>()).unwrap_or_default();
    let review = detail(fx.blind_task.as_str(), &user);
    let both = ["the lead's: l.log", "its own: b.log"];
    assert_eq!(texts(&review["findings"][0]["notes"]), both);
    assert_eq!(review["notes"], json!([]));
    let cause = detail(&fix, &fx.worker)["cause_finding"].clone();
    assert_eq!((texts(&cause["notes"]), cause["state"].as_str(), cause["decided_note"].as_str()), (both.map(String::from).to_vec(), Some("revised"), Some("with a set")));
    assert_eq!(texts(&detail(fx.blind_task.as_str(), &fx.blind)["findings"][0]["notes"]), ["its own: b.log"]);
    let work = detail(task.as_str(), &user);
    assert_eq!(texts(&work["notes"]), ["of the task: t.log", ": a.png"]);
    let read = |n: &Value, token: &str| get(s.port, &format!("/api/attachments/{}", n["files"][0]["id"].as_str().unwrap()), token).status;
    for (n, blind) in [(&work["notes"][0], 403), (&review["findings"][0]["notes"][0], 404), (&review["findings"][0]["notes"][1], 200)] {
        assert_eq!([&user, &fx.manager, &fx.teamlead, &fx.worker].map(|t| read(n, t)), [200; 4], "{n}");
        assert_eq!([&fx.other_worker, &fx.other_teamlead].map(|t| read(n, t)), [403; 2], "{n}");
        assert_eq!(read(n, &fx.blind), blind, "{n}");
    }
}

/// Each file sent is named once, by the note or by one finding; the limits are a post's, over
/// the whole command; what is refused leaves no row.
#[test]
fn a_deliverys_files_are_each_named_once_and_have_a_posts_limits() {
    use workriver::http::answer::{MOST_FILES, MOST_NAME};
    let (fx, s, _, task) = served_with_work();
    let two: &[(&str, &[u8])] = &[("a.txt", b"a"), ("b.txt", b"b")];
    let deliver = |json: Value, files: &[(&str, &[u8])]| write_with_files(s.port, &fx.worker, &task, "deliver", &json, files);
    for named in [json!([]), json!([0]), json!([0, 0]), json!([0, 1, 1]), json!([0, 2])] {
        assert_eq!(deliver(json!({"note": "n", "files": named}), two).code(), "http.files_named_once", "{named}");
    }
    assert_eq!(deliver(json!({"note": "n", "files": [0, 1], "findings": [{"level": "p1", "text": "t", "impact": "i", "places": ["a"], "files": [1]}]}), two).code(), "http.files_named_once");
    let many: Vec<String> = (0..=MOST_FILES).map(|i| format!("f{i}.txt")).collect();
    let many: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    let long = "n".repeat(MOST_NAME + 1);
    for (write, json) in [("deliver", json!({"note": "n"})), ("evidence", json!({"command": "c", "result": "r"})), ("notes", json!({"text": "n"}))] {
        assert_eq!(write_with_files(s.port, &fx.worker, &task, write, &json, &many).code(), "http.too_many_files", "{write}");
        assert_eq!(write_with_files(s.port, &fx.worker, &task, write, &json, &[(&long, b"x")]).code(), "http.name_too_long", "{write}");
    }
    // Of what chat would leave nothing of, nothing is said.
    let unseen = " \u{200b}\u{2060}\n";
    assert_eq!(deliver(json!({"note": unseen, "files": [0]}), &[("a.txt", b"a")]).status, 422);
    assert_eq!(post(s.port, &format!("/api/tasks/{task}/notes"), &fx.worker, &json!({"text": unseen})).status, 422);
    let b = &fx.blind_task;
    let _ = ok(post(s.port, &format!("/api/tasks/{b}/start"), &fx.blind, &json!({})));
    let found = |field: &str, to: Value| { let mut f = json!({"level": "p1", "text": "t", "impact": "i", "places": ["a"], "files": [0]}); f[field] = to; json!({"note": "n", "reviewed_sha": sha("a1"), "findings": [f]}) };
    for (field, to) in [("text", json!(unseen)), ("impact", json!(unseen)), ("places", json!([unseen]))] {
        let r = write_with_files(s.port, &fx.blind, b, "deliver", &found(field, to), &[("a.txt", b"a")]);
        assert!(r.status == 422 && r.body.contains("a finding needs"), "{field}: {}", r.body);
    }
    // Known bad before any is stored: an implementation has no findings and names no commit.
    for json in [json!({"note": "n", "findings": [{"level": "p1", "text": "t", "impact": "i", "places": ["a"], "files": [0]}]}), json!({"note": " ", "files": [0]}), json!({"note": "n", "files": [0], "reviewed_sha": sha("a")})] {
        assert_eq!(deliver(json.clone(), &[("a.txt", b"a")]).status, 422, "{json}");
    }
    assert_eq!(write_with_files(s.port, &fx.worker, &task, "evidence", &json!({"command": "c", "result": " "}), &[("a.txt", b"a")]).status, 422);
    assert_eq!(files_on_disk(&fx), BTreeSet::new(), "nothing stored of a refused one");
    let rows = || store(&fx).query_row("SELECT count(*) FROM attachment", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(rows(), 0);
    // An addition can be its files alone: words nobody sees are none.
    let _ = ok(write_with_files(s.port, &fx.worker, &task, "notes", &json!({"text": unseen}), &[("a.txt", b"a")]));
    assert_eq!(ok(get(s.port, &format!("/api/tasks/{task}"), &fx.worker))["task"]["notes"][0]["text"], json!(""));
    // More than every other route's 1 MiB.
    let big = vec![b'x'; 2 << 20];
    let _ = ok(write_with_files(s.port, &fx.worker, &task, "evidence", &json!({"command": "c", "result": "r"}), &[("big.log", &big)]));
    let _ = ok(deliver(json!({"note": "n", "files": [0]}), &[("big.log", &big)]));
    assert_eq!((rows(), files_on_disk(&fx).len()), (3, 2), "one more file, in two rows");
    // Delivered: not again, and no byte of it; a check still may be added.
    let again = deliver(json!({"note": "n", "files": [0]}), &[("again.txt", b"again")]);
    assert!(again.status == 422 && again.body.contains("not doing"), "{}", again.body);
    assert_eq!(files_on_disk(&fx).len(), 2);
}

/// The texts of one command on a task fit in 1 MiB together, with files or without, whoever
/// sends them: what is taken can be read back. Its files have the post's budget still.
#[test]
fn the_texts_of_a_command_on_a_task_have_their_own_limit() {
    use workriver::http::answer::{BODY_MOST, TEXTS_TOO_LARGE};
    let (fx, s, user, task) = served_with_work();
    let big = vec![b'x'; 2 << 20];
    let file: &[(&str, &[u8])] = &[("big.log", &big)];
    let long = "t".repeat(BODY_MOST);
    let each = [
        ("deliver", fx.worker.as_str(), &task, json!({"note": long, "files": [0]})),
        ("evidence", fx.worker.as_str(), &task, json!({"command": "c", "result": long})),
        ("notes", fx.worker.as_str(), &task, json!({"text": long})),
        ("answer", user.as_str(), &fx.gate, json!({"result": "problem", "text": long})),
    ];
    for (write, by, id, json) in &each {
        for r in [write_with_files(s.port, by, id, write, json, file), post(s.port, &format!("/api/tasks/{id}/{write}"), by, json)] {
            assert_eq!((r.status, r.code().as_str()), (422, "http.texts_too_large"), "{write}: {}", r.body);
            assert!(r.body.contains(TEXTS_TOO_LARGE), "{}", r.body);
        }
    }
    assert_eq!(files_on_disk(&fx), BTreeSet::new());
    // At the limit to the byte, files beside it.
    let empty = json!({"note": "", "files": [0]}).to_string().len();
    let note = "n".repeat(BODY_MOST - empty);
    assert_eq!(write_with_files(s.port, &fx.worker, &task, "deliver", &json!({"note": format!("{note}n"), "files": [0]}), file).code(), "http.texts_too_large");
    let _ = ok(write_with_files(s.port, &fx.worker, &task, "deliver", &json!({"note": note, "files": [0]}), file));
}

/// What is refused for the state its task or team is in already leaves no byte: a dropped task
/// (its agent stays on it) and a team that works no more.
#[test]
fn files_for_a_dropped_task_or_a_stopped_team_are_not_stored() {
    let (fx, s, user, task) = served_with_work();
    let file: &[(&str, &[u8])] = &[("late.txt", b"late")];
    let check = json!({"command": "c", "result": "r"});
    let note = json!({"note": "n", "files": [0]});
    let refused = |write: &str, json: &Value, why: &str| {
        let r = write_with_files(s.port, &fx.worker, &task, write, json, file);
        assert!(r.status == 422 && r.body.contains(why), "{write}: {}", r.body);
        assert_eq!(files_on_disk(&fx), BTreeSet::new(), "{write}: {why}");
    };
    let state = |sql: &str, id: &str| assert_eq!(store(&fx).execute(sql, [id]).unwrap(), 1);
    state("UPDATE team SET state = 'stopped' WHERE intent_id = ?1", fx.team.intent.as_str());
    refused("deliver", &note, "not working");
    state("UPDATE team SET state = 'working' WHERE intent_id = ?1", fx.team.intent.as_str());
    let _ = ok(post(s.port, &format!("/api/tasks/{task}/drop"), &fx.teamlead, &json!({"reason": "x"})));
    assert!(ok(get(s.port, &format!("/api/tasks/{task}"), &user))["task"]["agent"].is_string());
    refused("deliver", &note, "not doing");
    refused("evidence", &check, "is dropped");
    refused("notes", &json!({"text": "n"}), "is dropped");
}

/// A gate's answer has a post's budget and its limits on files, for a caller its token names.
#[test]
fn a_gates_answer_has_a_posts_budget_and_limits() {
    use workriver::http::answer::{MOST_FILES, MOST_NAME};
    let (fx, s, user) = served_up();
    let gate = fx.gate.as_str();
    let done = json!({"result": "done"});
    let names: Vec<String> = (0..=MOST_FILES).map(|i| format!("f{i}.txt")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    assert_eq!(answer_with_files(s.port, &user, gate, &done, &many).code(), "http.too_many_files");
    let long = "n".repeat(MOST_NAME + 1);
    assert_eq!(answer_with_files(s.port, &user, gate, &done, &[(&long, b"x")]).code(), "http.name_too_long");
    assert_eq!(answer_with_files(s.port, &user, gate, &json!({"result": "problem", "text": " "}), &[("a.png", b"x")]).code(), "inputs.problem_without_text");
    assert_eq!(files_on_disk(&fx).len(), 0, "nothing stored of a refused one");
    let big = vec![b'x'; 3 << 20];
    assert_eq!(ok(answer_with_files(s.port, &user, gate, &done, &[("big.png", &big)]))["answer"]["progress"], json!("confirmed"));
}

/// The attachment rows of `message`, as the store holds them: id, name, mime, size, sha256.
fn rows_of(fx: &Fx, message: &str) -> Vec<(String, String, String, i64, String)> {
    store(fx)
        .prepare("SELECT id, name, mime, size, sha256 FROM attachment WHERE owner_id = ?1 ORDER BY no")
        .unwrap()
        .query_map([message], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn files_on_disk(fx: &Fx) -> BTreeSet<String> {
    std::fs::read_dir(workriver::files::dir(&fx.data)).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

/// W22, W23, T18, T19 with files (W32, T20, page.md 21.2 "Writes"): each post's files are its
/// rows, in the order sent, typed by their names; R16 reads each by its message's right
/// alone, for the user, a worker of that intent, a worker of another intent and a blind
/// reviewer (rule 1), and a row of the same bytes under another message needs that message's
/// right (permissions.md 8, substitution).
#[test]
fn a_posts_files_are_read_by_whoever_reads_its_message() {
    let (fx, s, user) = served();
    let i = fx.team.intent.as_str();
    let text = |m: &Value| m["message"]["id"].as_str().unwrap().to_string();
    // The user's, in the intent's channel: the type is the name's, never the browser's.
    let mine = text(&ok(post_files(s.port, &user, &json!({"place": format!("intent:{i}"), "text": "see these"}), &[("shot.png", b"PNG-ish bytes"), ("notes.md", b"# notes")])));
    let rows = rows_of(&fx, &mine);
    assert_eq!(rows.iter().map(|r| (r.1.as_str(), r.2.as_str(), r.3)).collect::<Vec<_>>(), vec![("shot.png", "image/png", 13), ("notes.md", "text/markdown", 7)]);
    // The blind reviewer's, in its thread (T19, T20).
    let root: String = store(&fx).query_row("SELECT thread_root FROM task WHERE id = ?1", [fx.blind_task.as_str()], |r| r.get(0)).unwrap();
    let blind = text(&ok(post_files(s.port, &fx.blind, &json!({"place": format!("intent:{i}"), "root": root, "to": "teamlead", "text": "my log"}), &[("review.log", b"blind's log")])));
    // A worker of the other intent, in its own channel, with the bytes of the user's picture:
    // a row of its own, the one file.
    let o = fx.other.intent.as_str();
    let theirs = text(&ok(post_files(s.port, &fx.other_worker, &json!({"place": format!("intent:{o}"), "to": "teamlead", "text": "same picture"}), &[("copy.png", b"PNG-ish bytes")])));
    let (pic, md, log, copy) = (&rows[0], &rows[1], &rows_of(&fx, &blind)[0], &rows_of(&fx, &theirs)[0]);
    assert_eq!(copy.4, pic.4, "the same bytes");
    assert_ne!(copy.0, pic.0, "two rows");
    assert_eq!(files_on_disk(&fx), [pic.4.clone(), md.4.clone(), log.4.clone()].into_iter().collect(), "one file each");

    let read = |token: &str, id: &str| get(s.port, &format!("/api/attachments/{id}"), token);
    let a = read(&user, &pic.0);
    assert_eq!((a.status, a.body.as_str()), (200, "PNG-ish bytes"));
    assert_eq!((a.header("content-type"), a.header("content-length"), a.header("x-content-type-options"), a.header("content-security-policy")), (Some("image/png"), Some("13"), Some("nosniff"), Some("sandbox")));
    // The browser may keep the bytes, for the user's browser alone, but never uses them without
    // asking (`no-cache`): the tag is their hash, and a read naming it is answered with no body,
    // after the reader's right was checked as for the bytes; a tag of other bytes gets them.
    let tag = format!("\"{}\"", pic.4);
    assert_eq!((a.header("cache-control"), a.header("etag")), (Some("private, no-cache"), Some(tag.as_str())));
    let again = |token: Option<&str>, id: &str, tag: &str| {
        let bearer = token.map(|t| format!("Bearer {t}"));
        let mut head = vec![("If-None-Match", tag)];
        if let Some(b) = &bearer {
            head.push(("Authorization", b.as_str()));
        }
        request(s.port, "GET", &format!("/api/attachments/{id}"), &head, None)
    };
    let kept = again(Some(&user), &pic.0, &tag);
    assert_eq!((kept.status, kept.body.as_str(), kept.header("etag")), (304, "", Some(tag.as_str())));
    assert_eq!(again(Some(&user), &pic.0, &format!("W/{tag}")).status, 304);
    // Only our one tag as it was given: anything else gets the bytes, a wildcard and a list too.
    let other = format!("\"{}\"", md.4);
    for asked in [other.as_str(), "\"abc,*,def\"", "*", &format!("{tag}, {other}"), &format!("W/W/{tag}")] {
        let a = again(Some(&user), &pic.0, asked);
        assert_eq!((a.status, a.body.as_str()), (200, "PNG-ish bytes"), "If-None-Match: {asked}");
    }
    // Never 304 before the right: no session, and a reader whose message it is not.
    assert_eq!(again(None, &pic.0, &tag).status, 401);
    let blind_kept = again(Some(&fx.blind), &pic.0, &tag);
    assert_eq!((blind_kept.status, blind_kept.code()), (403, "chat.out_of_scope".to_string()));
    assert_eq!(read(&user, &md.0).header("content-type"), Some("text/markdown"));
    // Who reads which, by its message's right (R14): the user all; the intent's worker its
    // intent's, threads too; the blind reviewer its thread alone; the other intent's worker
    // its own row, never the user's of the same bytes.
    let cases: [(&str, &str, &String, u16); 12] = [
        ("user", &user, &log.0, 200),
        ("user", &user, &copy.0, 200),
        ("worker", &fx.worker, &pic.0, 200),
        ("worker", &fx.worker, &log.0, 200),
        ("worker", &fx.worker, &copy.0, 403),
        ("blind", &fx.blind, &log.0, 200),
        ("blind", &fx.blind, &pic.0, 403),
        ("blind", &fx.blind, &copy.0, 403),
        ("other", &fx.other_worker, &copy.0, 200),
        ("other", &fx.other_worker, &pic.0, 403),
        ("other", &fx.other_worker, &log.0, 403),
        ("manager", &fx.manager, &pic.0, 200),
    ];
    for (who, token, id, status) in cases {
        let a = read(token, id);
        assert_eq!(a.status, status, "{who} reading {id}: {}", a.body);
        if status == 403 {
            assert_eq!((a.code(), a.json()["refused"]["params"]["row"].clone()), ("chat.out_of_scope".to_string(), json!("R14")), "{who}: {}", a.body);
        }
    }
    let nobody = read(&user, workriver::ids::AttachmentId::new().as_str());
    assert_eq!((nobody.status, nobody.code()), (404, "files.not_here".to_string()));
    // The hash names nothing.
    assert_eq!(read(&user, &pic.4).status, 422);
}

/// A post has at most `MOST_FILES` files, each named in at most `MOST_NAME` bytes (page.md
/// 14.2): a message's files are read whole with it in every page, so they are bounded where
/// they come in; nothing of a post refused so is written.
#[test]
fn a_posts_files_are_bounded_in_number_and_name() {
    use workriver::http::answer::{MOST_FILES, MOST_NAME};
    let (fx, s, _user) = served();
    let place = format!("intent:{}", fx.team.intent.as_str());
    let post = json!({"place": place, "to": "human", "text": "files"});
    let names: Vec<String> = (0..=MOST_FILES).map(|i| format!("f{i}.txt")).collect();
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    let a = post_files(s.port, &fx.worker, &post, &files);
    assert_eq!((a.status, a.code()), (422, "http.too_many_files".to_string()), "{}", a.body);
    let long = format!("{}.txt", "n".repeat(MOST_NAME - 3));
    let a = post_files(s.port, &fx.worker, &post, &[(long.as_str(), b"x")]);
    assert_eq!((a.status, a.code()), (422, "http.name_too_long".to_string()), "{}", a.body);
    let rows: i64 = store(&fx).query_row("SELECT COUNT(*) FROM attachment", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0, "nothing of either is written");
    // At the bounds: taken.
    let m = ok(post_files(s.port, &fx.worker, &post, &files[..MOST_FILES]));
    assert_eq!(m["message"]["attachments"].as_array().unwrap().len(), MOST_FILES);
    let fits = format!("{}.txt", "n".repeat(MOST_NAME - 4));
    let m = ok(post_files(s.port, &fx.worker, &post, &[(fits.as_str(), b"x")]));
    assert_eq!(m["message"]["attachments"][0]["name"], json!(fits));
}

/// The same draft again is the same message, its files once (page.md 21.2); a post has a
/// text, files or not (chat's one rule: until a step gives agents a message's files, a post
/// of files alone would reach an agent as nothing), and nothing of a post refused so is
/// written; a post's parts are `post` and `file`, each file named.
#[test]
fn a_draft_posts_its_files_once_and_a_post_of_files_has_a_text() {
    let (fx, s, user) = served();
    let place = format!("project:{}", fx.w.project.as_str());
    let draft = workriver::ids::DraftId::new();
    let body = json!({"place": place, "text": "twice", "draft": draft.as_str()});
    let first = ok(post_files(s.port, &user, &body, &[("a.txt", b"first")]))["message"]["id"].clone();
    let again = ok(post_files(s.port, &user, &body, &[("b.txt", b"second"), ("c.txt", b"third")]))["message"]["id"].clone();
    assert_eq!(first, again);
    let rows = rows_of(&fx, first.as_str().unwrap());
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), vec!["a.txt"], "its files once");
    for to in [json!(null), json!("manager")] {
        let only = post_files(s.port, &user, &json!({"place": place, "to": to, "text": " "}), &[("only.png", b"picture")]);
        assert_eq!((only.status, only.code()), (422, "chat.empty_text".to_string()), "to {to}");
    }
    let rows: i64 = store(&fx).query_row("SELECT COUNT(*) FROM attachment", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 1, "the first post's file alone");
    let none = post(s.port, "/api/chat/post", &user, &json!({"place": place, "text": " "}));
    assert_eq!((none.status, none.code()), (422, "chat.empty_text".to_string()));
    let ct = format!("multipart/form-data; boundary={BOUNDARY}");
    let refused = |body: Vec<u8>| send(s.port, "/api/chat/post", &user, &ct, &body).code();
    assert_eq!(refused(multipart(None, &[("x.txt", b"x")])), "http.no_post");
    assert_eq!(refused(multipart(Some(&json!({"place": place, "text": "t"})), &[("", b"x")])), "http.file_without_name");
    let one = multipart(Some(&json!({"place": place, "text": "t"})), &[]);
    let end = format!("--{BOUNDARY}--\r\n").len();
    let two = [&one[..one.len() - end], &one[..]].concat();
    assert_eq!(refused(two), "http.two_posts");
    let other = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"other\"\r\n\r\nx\r\n--{BOUNDARY}--\r\n");
    assert_eq!(refused(other.into_bytes()), "http.bad_part");
}

/// A post with files is told by its media type, `multipart/form-data`, compared whole and in
/// any case (RFC 9110 8.3.1); the boundary is the multipart reader's.
#[test]
fn a_post_with_files_is_told_by_its_media_type_in_any_case() {
    let (fx, s, user) = served();
    let place = format!("project:{}", fx.w.project.as_str());
    let body = multipart(Some(&json!({"place": place, "text": "cased"})), &[("a.txt", b"a")]);
    for ct in [format!("Multipart/Form-Data; boundary={BOUNDARY}"), format!("MULTIPART/form-DATA;boundary={BOUNDARY}")] {
        let a = send(s.port, "/api/chat/post", &user, &ct, &body);
        assert_eq!(a.status, 200, "{ct}: {}", a.body);
        assert_eq!(a.json()["message"]["attachments"].as_array().unwrap().len(), 1, "{ct}");
    }
    // A type that only begins so is not it: the body is read as the JSON post it is not.
    let a = send(s.port, "/api/chat/post", &user, &format!("multipart/form-datax; boundary={BOUNDARY}"), &body);
    assert_eq!((a.status, a.code()), (422, "http.bad_body".to_string()), "{}", a.body);
}

/// A post refused leaves its bytes, which no row names, nobody reads, and the next start
/// removes (page.md 21.2).
#[test]
fn a_refused_posts_bytes_are_gone_at_the_next_start() {
    let (fx, s, _user) = served();
    let o = fx.other.intent.as_str();
    let r = post_files(s.port, &fx.worker, &json!({"place": format!("intent:{o}"), "to": "teamlead", "text": "not my intent"}), &[("x.txt", b"refused bytes")]);
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(store(&fx).query_row("SELECT COUNT(*) FROM attachment", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(files_on_disk(&fx).len(), 1, "written before the unit");
    drop(s);
    let s = Serve::start(&fx.data);
    assert!(files_on_disk(&fx).is_empty(), "{}", s.log());
}

/// The post's route has its own budget (`POST_BUDGET`), every other route keeps 1 MiB: a post
/// of 2 MiB of files is taken, a project of 2 MiB is not, and a post declared past the
/// budget is refused before its body is read, in the API's shape.
#[test]
fn a_post_has_its_own_budget() {
    let (fx, s, user) = served();
    let place = format!("project:{}", fx.w.project.as_str());
    let big = vec![b'x'; 2 << 20];
    let m = ok(post_files(s.port, &user, &json!({"place": place, "text": "a large log"}), &[("big.log", &big)]));
    assert_eq!(rows_of(&fx, m["message"]["id"].as_str().unwrap())[0].3, 2 << 20);
    // A body declared larger than its route takes is refused at its head, before it is sent:
    // nothing of it is awaited (the read gives up long before a body's time is out).
    let declared = |path: &str, bearer: Option<&str>, len: usize| {
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let auth = bearer.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
        write!(c, "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{auth}Content-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n", s.port).unwrap();
        let mut raw = Vec::new();
        c.read_to_end(&mut raw).unwrap_or_else(|e| panic!("{path} {len}: no answer at the head: {e}"));
        let a = parse(&raw);
        (a.status, a.code())
    };
    assert_eq!(declared("/api/projects", Some(&user), big.len()), (413, "http.body_too_large".to_string()), "every other route keeps 1 MiB");
    let (most, _) = workriver::http::answer::POST_BUDGET;
    assert_eq!(declared("/api/chat/post", Some(&user), most + 1), (413, "http.body_too_large".to_string()));
    // The post's budget is given only to a caller its token names: without one, the route keeps
    // every route's 1 MiB; a token that names nobody is refused before any of the body.
    assert_eq!(declared("/api/chat/post", None, big.len()), (413, "http.body_too_large".to_string()), "no bearer");
    assert_eq!(declared("/api/chat/post", Some("not-a-token"), big.len()).0, 401, "a token of nobody");
}

/// Every read of messages carries each message's files' rows, in the order posted (page.md
/// 14.1, rule 1's `chat` row): a page back and around, one message, several, the
/// unread rows and a post's answer; for a blind reviewer its thread's, as it reads them. A
/// message with no file has an empty list.
#[test]
fn every_read_of_messages_carries_their_files() {
    let (fx, s, user) = served();
    let i = fx.team.intent.as_str();
    let posted = ok(post_files(s.port, &fx.worker, &json!({"place": format!("intent:{i}"), "to": "human", "text": "two files"}), &[("b.txt", b"bee"), ("a.png", b"ay")]));
    let id = posted["message"]["id"].as_str().unwrap().to_string();
    let rows = rows_of(&fx, &id);
    let want = json!([
        {"id": rows[0].0, "name": "b.txt", "mime": "text/plain", "size": 3},
        {"id": rows[1].0, "name": "a.png", "mime": "image/png", "size": 2},
    ]);
    assert_eq!(posted["message"]["attachments"], want, "the post's answer");
    let plain = ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("intent:{i}"), "text": "no file"})))["message"].clone();
    assert_eq!(plain["attachments"], json!([]));
    let find = |list: &Value| list.as_array().unwrap().iter().find(|m| m["id"] == json!(id)).cloned().unwrap_or_else(|| panic!("{list}"));
    let chat = format!("/api/chat?place=intent:{i}");
    let page = ok(get(s.port, &chat, &user));
    assert_eq!(find(&page["messages"])["attachments"], want, "a page back");
    assert_eq!(find(&ok(get(s.port, &format!("{chat}&around={id}"), &user))["messages"])["attachments"], want, "around");
    assert_eq!(ok(get(s.port, &format!("/api/messages/{id}"), &user))["message"]["attachments"], want, "one");
    let twice = ok(get(s.port, &format!("/api/messages?ids={id},{id}"), &user))["items"].clone();
    assert_eq!((twice[0]["attachments"].clone(), twice[1]["attachments"].clone()), (want.clone(), want.clone()), "named twice, each whole");
    assert_eq!(find(&ok(get(s.port, &format!("/api/unread?place=intent:{i}"), &user))["items"])["attachments"], want, "unread");
    assert_eq!(find(&ok(get(s.port, &chat, &fx.teamlead))["messages"])["attachments"], want, "a teamlead of the intent");
    // A blind reviewer reads its thread's files and no other message.
    let root: String = store(&fx).query_row("SELECT thread_root FROM task WHERE id = ?1", [fx.blind_task.as_str()], |r| r.get(0)).unwrap();
    let blind = ok(post_files(s.port, &fx.blind, &json!({"place": format!("intent:{i}"), "root": root, "to": "teamlead", "text": "in my thread"}), &[("r.log", b"log")]))["message"]["id"].as_str().unwrap().to_string();
    let thread = ok(get(s.port, &format!("{chat}&root={root}"), &fx.blind));
    let mine = thread["messages"].as_array().unwrap().iter().find(|m| m["id"] == json!(blind)).cloned().unwrap();
    assert_eq!(mine["attachments"][0]["name"], json!("r.log"));
    let other = get(s.port, &format!("/api/messages/{id}"), &fx.blind);
    assert_eq!(other.status, 403, "{}", other.body);
}

#[path = "entry/cli.rs"]
mod cli;
#[path = "entry/command_inventory.rs"]
mod command_inventory;

#[path = "entry/registration.rs"]
mod registration;
#[path = "entry/copies.rs"]
mod copies;
