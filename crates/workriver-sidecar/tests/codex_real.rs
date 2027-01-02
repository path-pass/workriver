//! The real Codex, measured (sidecar.md 14.1.3, commit 4: "Measure first; no adapter"). The
//! cases are the record: each says what Codex is given and what behaviour is expected, and
//! runs against whatever version is installed.
//!
//! Each case drives `codex app-server` with the tests' JSON-RPC client (`codex/client.rs`)
//! against a scripted Responses stream on 127.0.0.1 (`codex/stream.rs`), in a temporary
//! `HOME` and `CODEX_HOME` (`codex/home.rs`): no model, no network, no account, nothing of the
//! user's own Codex directory read. Each case's doc says: given, expected (what the design file
//! assumes), and what the measured version does.
//!
//! A case states points (`codex/point.rs`): each an expectation stated up front in parts, and a
//! verdict computed only from the frames the binary sent, named by request, item and turn id:
//! found (every part positively seen), not found (a part seen otherwise), unknown (a part not
//! seen within the window), not triggered (what the point is about positively did not come). A
//! run that could not collect what its points read fails the case. Each case has a pure judge,
//! and `every_case_can_fail` (not ignored) checks every point of the version's list: the
//! judge's verdict of frames as that version sent them is the list's, and of frames in which
//! the behaviour is otherwise it is the other one stated. A point no such frames can be written
//! for is marked baseline only in the list.
//!
//! The binary is `CODEX_BIN` (a path or a name on `PATH`), else `codex` on `PATH`; its version
//! is read from the handshake. The cases are ignored, as libtest's `#[ignore]`: `cargo test
//! --workspace` lists them and runs none. Run them with `cargo test -p workriver-sidecar --test
//! codex_real -- --ignored [part of a name]` (`CODEX_MEASURE_JOBS`, default 3, at once). That
//! verifies: each case's points are compared with what its version is known to do
//! (`codex/expected.rs`, one list per version), and a version with no list fails. `--collect`
//! instead reports, prints the version's list as `expected.rs` holds it, and ends as collected
//! (exit 2), never ok.
//!
//! The frames stay in memory; nothing is written to the repository. A failed case's frames
//! are written to a temporary directory the run makes, scrubbed of this machine's paths and
//! names; what is printed goes through the same scrub and scan. `a_kept_dump_names_no_machine`,
//! not ignored, guards what a dump may hold. This binary has a main of its own because it is
//! also the stdio MCP server Codex starts (`--mcp-server <report>`).

// `tests/codex.rs` is the Lines cases' own test target: this one names its support by path.
#[path = "codex/mod.rs"]
mod codex;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use codex::client::{Codex, thread_params, turn_params};
use codex::home::Home;
use codex::stream::{self, Call, Reply, Script, Stream};
use codex::point::{self, Frames, Point, Seen};
use codex::rig::{self, Got, Product};
use codex::{Case, STEP, Verdict, WINDOW, product};
use serde_json::{Value, json};
use workriver_sidecar::protocol::{Live, ToDaemon, TurnHow};
use workriver_sidecar::testing::prompt;

// ---- what the cases share ---------------------------------------------------------------

/// One run: the stream with its script, the temporary directories and the binary, after
/// the handshake.
struct Run {
    stream: Stream,
    home: Home,
    codex: Codex,
}

/// The temporary configuration's three parts (`Home::new`).
#[derive(Default, Clone, Copy)]
struct Config<'a> {
    top: &'a str,
    features: &'a str,
    tables: &'a str,
}

fn run(case: &Case, script: Script, cfg: Config) -> Run {
    run_with(case, script, cfg, true, &[])
}

fn run_with(case: &Case, script: Script, cfg: Config, experimental: bool, env: &[(&str, &str)]) -> Run {
    let stream = Stream::start(case.rec.clone(), script);
    let home = Home::new(&case.rec, &stream.base_url(), cfg.top, cfg.features, cfg.tables);
    let codex = start(case, &home, experimental, env);
    Run { stream, home, codex }
}

/// A fresh app-server on the same directories (a resume after a restart).
fn start(case: &Case, home: &Home, experimental: bool, env: &[(&str, &str)]) -> Codex {
    let mut c = Codex::start(&case.binary, home, &case.rec, env);
    let r = c.handshake(experimental);
    c.note("handshake", r);
    c
}

fn thread_start(c: &mut Codex, params: Value) -> String {
    let r = c.call("thread/start", params).expect("thread/start succeeds");
    r.pointer("/thread/id").and_then(Value::as_str).expect("a thread id").to_string()
}

/// A `turn/start`; the turn's id from its reply.
fn turn(c: &mut Codex, thread: &str, text: &str, action: &str) -> String {
    let r = c.call("turn/start", turn_params(thread, text, action)).expect("turn/start succeeds");
    r.pointer("/turn/id").and_then(Value::as_str).expect("a turn id").to_string()
}

fn method(f: &Value) -> &str {
    f.get("method").and_then(Value::as_str).unwrap_or("")
}

/// The string at `p`; "" when the frame has none. Read of what the binary sent, not of a
/// collection: "" is never an id, a method or a status a judge compares with, so a frame
/// without the field names nothing (and is judged as the frame it is).
fn str_at<'a>(f: &'a Value, p: &str) -> &'a str {
    f.pointer(p).and_then(Value::as_str).unwrap_or("")
}

/// The frames from `from` on, as `method` (and the item's type and status for items), for a
/// finding's words.
fn outline(c: &Codex, from: usize) -> Vec<String> {
    c.frames()[from..]
        .iter()
        .map(|f| match method(f) {
            "" => format!("reply {}", f.get("id").cloned().unwrap_or(Value::Null)),
            m if m.starts_with("item/") && f.pointer("/params/item").is_some() => {
                format!("{m} {} {}", str_at(f, "/params/item/type"), str_at(f, "/params/item/status"))
            }
            "turn/completed" => format!("turn/completed {}", str_at(f, "/params/turn/status")),
            m if f.get("id").is_some() => format!("request {m}"),
            m => m.to_string(),
        })
        .filter(|s| !s.contains("Delta") && !s.contains("delta"))
        .collect()
}

/// The script used by most cases: the first request gets `first`, later ones a message.
fn once(first: Vec<Value>) -> Script {
    stream::once(first)
}

// ---- M1 ---------------------------------------------------------------------------------

/// One row of `every_case_can_fail`: a measured point, what its judge gives of
/// frames as Codex sent them, and of frames in which the behaviour is otherwise, which must
/// be `becomes`.
struct Counter {
    case: &'static str,
    point: String,
    otherwise: String,
    as_measured: Verdict,
    changed: Verdict,
    becomes: Verdict,
    /// Frames the judge must not read (an anchor): the verdict stays the list's own.
    unread: bool,
}

fn row(case: &'static str, point: impl Into<String>, otherwise: impl Into<String>, as_measured: Verdict, changed: Verdict, becomes: Verdict) -> Counter {
    Counter { case, point: point.into(), otherwise: otherwise.into(), as_measured, changed, becomes, unread: false }
}

/// A row of frames added where the judge must not read them: the verdict must not change.
fn same(case: &'static str, point: impl Into<String>, otherwise: impl Into<String>, as_measured: Verdict, changed: Verdict) -> Counter {
    Counter { case, point: point.into(), otherwise: otherwise.into(), as_measured, changed, becomes: as_measured, unread: true }
}

/// Frames a judge must refuse: the collection fault fails the case (`point::broken`).
fn must_fail() -> Vec<(&'static str, Box<dyn Fn()>)> {
    let (_, methods, of) = m3_kinds()[0];
    let m3 = move |frames: Vec<Value>| -> Box<dyn Fn()> { Box::new(move || drop(judge_streamed("agent message", &frames, "u1", methods, of))) };
    vec![
        ("m3: a delta that names no item", m3(vec![nf(methods[0], json!({"delta": "a"})), nf("item/completed", json!({"item": {"id": "i1", "text": "a"}})), turn_done("u1", "completed")])),
        ("m3: a completed item without its id", m3(vec![nf(methods[0], json!({"itemId": "i1", "delta": "a"})), nf("item/completed", json!({"item": {"text": "a"}})), turn_done("u1", "completed")])),
    ]
}

use Verdict::{Found, NotFound, Unknown};

/// One counter-frame check: a point's verdict on frames as 0.174.0 sent them, and on frames
/// in which the behaviour is otherwise. The two must differ.
fn verdict_of(points: &[Point], name: &str) -> Verdict {
    points.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no point {name:?}")).verdict()
}

/// A frame of the binary's: a notification.
fn nf(m: &str, params: Value) -> Value {
    json!({"method": m, "params": params})
}

/// A request of the binary's.
fn rq(id: u64, m: &str, params: Value) -> Value {
    json!({"id": id, "method": m, "params": params})
}

fn turn_done(turn: &str, status: &str) -> Value {
    nf("turn/completed", json!({"turn": {"id": turn, "status": status}}))
}

fn item_done(id: &str, ty: &str, status: &str) -> Value {
    nf("item/completed", json!({"item": {"id": id, "type": ty, "status": status}}))
}

fn resolved_of(id: u64) -> Value {
    nf("serverRequest/resolved", json!({"requestId": id}))
}

fn counter_m1() -> Vec<Counter> {
    let hello = json!({"userAgent": "workriver_tests/0.174.0 (Mac OS 26; arm64) unknown"});
    let start = |reviewer: &str, model: Value| json!({"thread": {"id": "t1"}, "model": model, "approvalsReviewer": reviewer});
    let resume = |reviewer: &str, turns: Value| json!({"thread": {"id": "t1", "turns": turns}, "model": "m", "approvalsReviewer": reviewer});
    let ask = |offered: Value| vec![rq(0, "item/commandExecution/requestApproval", json!({"itemId": "call_m1", "turnId": "u1", "availableDecisions": offered})), turn_done("u1", "interrupted")];
    let good = json!(["accept", {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": []}}, "cancel"]);
    type Starts = Vec<(&'static str, Value)>;
    type Resumes = Vec<(&'static str, String, Value)>;
    type Asks = Vec<(bool, String, Vec<Value>)>;
    let base = || -> (Value, Starts, Resumes, Asks) {
        (
            hello.clone(),
            vec![("user", start("user", json!("m"))), ("auto_review", start("auto_review", json!("m")))],
            vec![("user", "t1".to_string(), resume("user", json!([]))), ("auto_review", "t1".to_string(), resume("auto_review", json!([])))],
            vec![(true, "u1".to_string(), ask(good.clone())), (false, "u1".to_string(), ask(good.clone()))],
        )
    };
    let v = |b: &(Value, Starts, Resumes, Asks), name: &str| verdict_of(&judge_m1(&b.0, &b.1, &b.2, &b.3), name);
    let mut out = Vec::new();
    let mut b = base();
    b.0 = json!({"userAgent": "codex"});
    out.push(row("m1", "handshake userAgent", "no client and version", v(&base(), "handshake userAgent"), v(&b, "handshake userAgent"), NotFound));
    for (k, r) in ["user", "auto_review"].into_iter().enumerate() {
        let other = if r == "user" { "auto_review" } else { "user" };
        let n = format!("thread/start ({r})");
        let mut b = base();
        b.1[k].1 = start(other, json!("m"));
        out.push(row("m1", &n, "answered in the other mode", v(&base(), &n), v(&b, &n), NotFound));
        let mut b = base();
        b.1[k].1 = start(r, Value::Null);
        out.push(row("m1", &n, "model null", v(&base(), &n), v(&b, &n), NotFound));
        let n = format!("thread/resume excludeTurns ({r})");
        let mut b = base();
        b.2[k].2 = resume(r, json!([{"id": "u0"}]));
        out.push(row("m1", &n, "turns given back", v(&base(), &n), v(&b, &n), NotFound));
    }
    for (k, e) in [true, false].into_iter().enumerate() {
        let n = format!("availableDecisions, experimentalApi {e}");
        let mut b = base();
        b.3[k].2 = ask(json!(["accept"]));
        out.push(row("m1", &n, "cancel not offered", v(&base(), &n), v(&b, &n), NotFound));
        let mut b = base();
        b.3[k].2 = vec![turn_done("u1", "completed")];
        out.push(row("m1", &n, "no request, the turn ended", v(&base(), &n), v(&b, &n), Verdict::NotTriggered));
    }
    out
}

/// M1. Given: the handshake with and without `experimentalApi`; `thread/start`, then
/// `thread/resume` with `excludeTurns`, in the modes `user` and `auto_review`; a command the
/// sandbox sends for approval. Expected (5.1): a start and a resume give the thread, its model
/// and the mode asked for, `excludeTurns` no turns, and `availableDecisions` only with
/// `experimentalApi`. 0.174.0: `userAgent` is `<client>/0.174.0 (...)`; start and resume as
/// expected in both modes; `availableDecisions` comes without `experimentalApi` too, and
/// offers `accept`, `acceptWithExecpolicyAmendment` and `cancel` (no `decline`, no
/// `acceptForSession`).
fn m1_handshake_start_resume(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let hello = r.codex.frames().iter().find_map(|f| f.get("result").filter(|x| x.get("userAgent").is_some()).cloned()).unwrap_or_else(|| point::broken("no handshake reply"));
    let mut starts = Vec::new();
    for reviewer in ["user", "auto_review"] {
        let res = r.codex.call("thread/start", thread_params(&r.home, reviewer, json!({}))).unwrap_or_else(|e| point::broken(e));
        let id = str_at(&res, "/thread/id").to_string();
        // One turn, so that a resume has turns it could give back.
        let m = r.codex.mark();
        let tid = turn(&mut r.codex, &id, "hello", &format!("act-m1-{reviewer}"));
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        starts.push((reviewer, res));
    }
    r.codex.close();
    let mut c = start(case, &r.home, true, &[]);
    let mut resumes = Vec::new();
    for (reviewer, res) in &starts {
        let id = str_at(res, "/thread/id");
        let got = c.call("thread/resume", thread_params(&r.home, reviewer, json!({"threadId": id, "excludeTurns": true}))).unwrap_or_else(|e| point::broken(e));
        resumes.push((*reviewer, id.to_string(), got));
    }
    c.close();
    // availableDecisions, with experimentalApi and without: the frames of each run.
    let mut asks = Vec::new();
    for experimental in [true, false] {
        let mut r = run_with(case, once(vec![stream::escalated("call_m1", "/bin/echo m1")]), Config::default(), experimental, &[]);
        let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
        let m = r.codex.mark();
        let tid = turn(&mut r.codex, &t, "run it", "act-m1-ad");
        if let Some((_, f)) = r.codex.request(m, STEP) {
            r.codex.answer(&f["id"], json!({"decision": "cancel"}));
        }
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        asks.push((experimental, tid, r.codex.close()));
    }
    for p in judge_m1(&hello, &starts, &resumes, &asks) {
        case.point(p);
    }
}

/// The names of the decisions a request offers (an object's one key, or the string).
fn decision_names(f: &Value) -> Option<Vec<String>> {
    f.pointer("/params/availableDecisions")?.as_array().map(|a| a.iter().map(|d| d.as_str().map(str::to_string).or_else(|| d.as_object().and_then(|o| o.keys().next().cloned())).unwrap_or_default()).collect())
}

/// The decisions 0.174.0 offers for an escalated command.
const OFFERED: [&str; 3] = ["accept", "acceptWithExecpolicyAmendment", "cancel"];

fn judge_m1(hello: &Value, starts: &[(&str, Value)], resumes: &[(&str, String, Value)], asks: &[(bool, String, Vec<Value>)]) -> Vec<Point> {
    let mut out = Vec::new();
    let ua = hello.get("userAgent").and_then(Value::as_str);
    out.push(Point::new("handshake userAgent").part("<client>/<version> (...)", Seen::is(Some(ua.is_some_and(|u| u.starts_with("workriver_tests/") && u.contains(" ("))), format!("{ua:?}"))));
    for (reviewer, res) in starts {
        out.push(
            Point::new(format!("thread/start ({reviewer})"))
                .part("a thread id", Seen::is(Some(!str_at(res, "/thread/id").is_empty()), str_at(res, "/thread/id")))
                .part("a model", Seen::is(Some(res["model"].as_str().is_some_and(|m| !m.is_empty())), res["model"].to_string()))
                .part("the mode asked for", Seen::eq(res["approvalsReviewer"].as_str(), *reviewer)),
        );
    }
    for (reviewer, id, res) in resumes {
        out.push(
            Point::new(format!("thread/resume excludeTurns ({reviewer})"))
                .part("the same thread", Seen::eq(res.pointer("/thread/id").and_then(Value::as_str), id.as_str()))
                .part("no turns", Seen::eq(res.pointer("/thread/turns").and_then(Value::as_array).map(Vec::len), 0))
                .part("a model", Seen::is(Some(res["model"].as_str().is_some_and(|m| !m.is_empty())), res["model"].to_string()))
                .part("the mode asked for", Seen::eq(res["approvalsReviewer"].as_str(), *reviewer)),
        );
    }
    for (experimental, tid, frames) in asks {
        let f = Frames(frames);
        let req = f.request(0, "item/commandExecution/requestApproval");
        let trigger = match (req, f.turn_end(tid)) {
            (Some(_), _) => Seen::Yes("the command approval came".into()),
            (None, Some(_)) => Seen::No("the turn ended with no approval".into()),
            (None, None) => Seen::NotSeen("no approval, no turn end".into()),
        };
        let offered = req.and_then(|(_, r)| decision_names(r));
        out.push(Point::new(format!("availableDecisions, experimentalApi {experimental}")).trigger("the command approval", trigger).part("offered", Seen::eq(offered, OFFERED.iter().map(|s| s.to_string()).collect())));
    }
    out
}

// ---- more of what the cases share --------------------------------------------------------

/// The echo of the action id: an item of a userMessage that names it.
fn echo(c: &Codex, from: usize, action: &str, limit: Duration) -> Option<(usize, Value)> {
    c.wait(from, limit, |f| method(f).starts_with("item/") && str_at(f, "/params/item/type") == "userMessage" && f.pointer("/params/item").is_some_and(|i| i.to_string().contains(&format!("\"{action}\""))))
}

/// The completed item of id `item` from `from` on.
fn item_completed(c: &Codex, from: usize, item: &str, limit: Duration) -> Option<(usize, Value)> {
    c.wait(from, limit, |f| method(f) == "item/completed" && str_at(f, "/params/item/id") == item)
}

/// A run with a queue, a thread in `ask` (`sandbox` overrides workspace-write), and the
/// first turn started; the turn's id and the place its frames start.
fn asked(case: &Case, q: &stream::Queue, cfg: Config, extra: Value) -> (Run, String, String, usize) {
    let mut r = run(case, q.script(), cfg);
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", extra));
    let m = r.codex.mark();
    let turn_id = turn(&mut r.codex, &t, "go", "act-1");
    (r, t, turn_id, m)
}

/// A file of the run's working directory, once it exists and is whole (written by rename). A
/// read or parse that fails is tried again until `limit`; None then, and every caller fails
/// the case on it.
fn witness(h: &Home, name: &str, limit: Duration) -> Option<Value> {
    let p = h.work.join(name);
    codex::until(limit, || std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()))
}

/// The test binary as a tool's command: it reports itself into `file` and waits for `gate`.
fn witness_cmd(file: &str, gate: &str) -> String {
    format!("echo \"$$ $CODEX_THREAD_ID\" > {file}.shell; '{}' --witness {file} {gate}", std::env::current_exe().unwrap().display())
}

/// Role: report this process (pid, parent, group, session, the variables asked of) into
/// `file`, then wait for `gate` to exist (60 s at most).
fn witness_role(file: &str, gate: &str) -> i32 {
    let mut env = serde_json::Map::new();
    for n in ["CODEX_THREAD_ID", "WORKRIVER_AGENT", "WORKRIVER_TOKEN"] {
        // Unset is the measured value (null); a value that is not UTF-8 is no read: the
        // witness then writes no report, and the case fails when it is not seen.
        let v = std::env::var_os(n).map(|v| v.into_string().unwrap_or_else(|v| panic!("{n} not UTF-8: {v:?}")));
        env.insert(n.into(), v.map(Value::String).unwrap_or(Value::Null));
    }
    // SAFETY: plain reads of this process's own ids.
    let (pid, ppid, pgid, sid) = unsafe { (libc::getpid(), libc::getppid(), libc::getpgid(0), libc::getsid(0)) };
    let v = json!({"pid": pid, "ppid": ppid, "pgid": pgid, "sid": sid, "env": env});
    std::fs::write(format!("{file}.tmp"), v.to_string()).unwrap();
    std::fs::rename(format!("{file}.tmp"), file).unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    // A gate that cannot be looked at is no gate seen: the witness fails (its command with it).
    while !Path::new(gate).try_exists().unwrap_or_else(|e| panic!("the gate {gate}: {e}")) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    0
}

/// The system's read of one process: its row and the variables `names`; `values` only for a
/// complete read (null: unreadable or gone).
fn system_read(pid: u32, names: &[&str]) -> Value {
    use workriver_sidecar::process::table::{Env, System, Table};
    let row = System.row(pid).unwrap_or_else(|e| point::broken(format!("the system's table, process {pid}: {e}")));
    let env = System.env(pid, names);
    // Unreadable and gone are the system's own answers: no values, which a judge reads as
    // not seen (unknown), never as found or not found. A failed read fails the case.
    let values = match &env {
        Env::Values(v) => json!(v),
        Env::Failed(e) => point::broken(format!("the system's read of process {pid}: {e}")),
        _ => Value::Null,
    };
    json!({"pid": pid, "row": row.map(|r| json!({"parent": r.parent, "group": r.group, "session": r.session, "name": r.name})), "env": format!("{env:?}"), "values": values})
}

/// What the system's read gave of its first variable: `Some(value or None)` for a complete
/// read, None for no read.
fn sys_var(sys: &Value) -> Option<Option<String>> {
    sys["values"].as_array().map(|a| a.first().and_then(Value::as_str).map(str::to_string))
}

/// Whether `pid` is under `root` by the system's table (its parent chain reaches it). Read
/// while `pid` is held alive (its witness waits on a gate), so every process of its chain is
/// there: a row not found or not read fails the case; only the chain's top is "not under".
fn under(pid: u32, root: u32) -> bool {
    use workriver_sidecar::process::table::{System, Table};
    let mut p = pid;
    for _ in 0..64 {
        if p == root {
            return true;
        }
        match System.row(p) {
            Ok(Some(r)) if r.parent != 0 && r.parent != p => p = r.parent,
            Ok(Some(_)) => return false,
            Ok(None) => point::broken(format!("process {p} of {pid}'s chain is not in the system's table while held")),
            Err(e) => point::broken(format!("the system's table, process {p}: {e}")),
        }
    }
    point::broken(format!("{pid}'s chain is longer than 64"))
}

// ---- M2 ---------------------------------------------------------------------------------

/// M2. Given: 20 turns, each a `turn/start`; then a `turn/start` while a turn runs. Expected:
/// one frame names a turn first, the same one every time; a second start joins the running
/// turn. 0.174.0: always the reply, then `turn/started`, then the echo of the user message
/// (17 to 167 ms from the write); the second start's reply names the running turn and no second
/// `turn/started` comes.
fn m2_turn_naming_and_join(case: &Case) {
    let q = stream::Queue::new();
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let mut turns = Vec::new();
    let mut times = Vec::new();
    for k in 0..20 {
        let m = r.codex.mark();
        let action = format!("act-m2-{k}");
        let t0 = Instant::now();
        let id = r.codex.send("turn/start", turn_params(&t, "hello", &action));
        let e = echo(&r.codex, m, &action, STEP);
        times.push(e.map(|_| t0.elapsed().as_millis() as u64));
        let reply = r.codex.reply_to(id, STEP).unwrap_or_else(|| point::broken("no reply to turn/start")).unwrap_or_else(|e| point::broken(e));
        r.codex.turn_end(m, Some(str_at(&reply, "/turn/id")), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        turns.push((id, action, m));
    }
    // The join.
    let gate = stream::Gate::new();
    q.push(stream::held("resp_held", gate.clone(), vec![stream::message("msg_held", "held")]));
    let m = r.codex.mark();
    let a = turn(&mut r.codex, &t, "first", "act-m2-a");
    assert!(gate.wait_held(STEP), "the turn's request reaches the stream");
    let b = r.codex.send("turn/start", turn_params(&t, "second", "act-m2-b"));
    // Its reply, a result or an error, is the binary's answer; the judge reads it from the frames.
    let _ = r.codex.reply_to(b, STEP).unwrap_or_else(|| point::broken("no reply to the second turn/start"));
    gate.release();
    r.codex.turn_end(m, Some(&a), STEP).unwrap_or_else(|| point::broken("the running turn did not end"));
    std::thread::sleep(Duration::from_secs(2));
    let frames = r.codex.close();
    for p in judge_m2(&frames, &turns, &times, (b, &a, m)) {
        case.point(p);
    }
}

/// The echo of the action id in `f` from `from` on: an item of a userMessage that names it.
fn echo_in(f: &Frames, from: usize, action: &str) -> Option<usize> {
    f.find(from, |x| method(x).starts_with("item/") && str_at(x, "/params/item/type") == "userMessage" && x.pointer("/params/item").is_some_and(|i| i.to_string().contains(&format!("\"{action}\"")))).map(|x| x.0)
}

fn judge_m2(frames: &[Value], turns: &[(u64, String, usize)], times: &[Option<u64>], join: (u64, &str, usize)) -> Vec<Point> {
    let f = Frames(frames);
    let mut orders = std::collections::BTreeMap::<String, usize>::new();
    let mut missing = Vec::new();
    for (id, action, from) in turns {
        let reply = f.reply(*id);
        let turn_id = reply.and_then(|(_, r)| r.ok()).map(|r| str_at(r, "/turn/id")).unwrap_or("");
        let started = f.find(*from, |x| method(x) == "turn/started" && str_at(x, "/params/turn/id") == turn_id).map(|x| x.0);
        let e = echo_in(&f, *from, action);
        match (reply.map(|r| r.0), started, e) {
            (Some(a), Some(b), Some(c)) => {
                let mut v = [(a, "reply"), (b, "turn/started"), (c, "echo")];
                v.sort();
                *orders.entry(v.iter().map(|x| x.1).collect::<Vec<_>>().join(" < ")).or_default() += 1;
            }
            other => missing.push(format!("{action}: {other:?}")),
        }
    }
    let one = if !missing.is_empty() { Seen::NotSeen(format!("frames not seen: {missing:?}")) } else { Seen::is(Some(orders.len() == 1), format!("{orders:?}")) };
    let all_echoed = times.iter().all(Option::is_some);
    let (b, a, from) = join;
    let joined = f.reply(b).map(|(_, r)| r.ok().map(|r| str_at(r, "/turn/id").to_string()).unwrap_or_default());
    let starts = f.all(from, |x| method(x) == "turn/started").len();
    vec![
        Point::new("which frame names a turn first, 20 turns").part("one order in every turn", one),
        Point::new("write to echo, ms, 20 turns (scripted stream)").part("an echo for every turn", Seen::is(if all_echoed { Some(true) } else { None }, format!("{times:?}"))),
        Point::new("a turn/start into a running turn: its reply names the running turn")
            .part("the reply names the running turn", Seen::eq(joined.as_deref(), a))
            .part("one turn/started since", Seen::eq(Some(starts), 1))
            .part("the running turn completed", Seen::eq(f.turn_end(a).map(|x| x.1), "completed")),
    ]
}

fn counter_m2() -> Vec<Counter> {
    let turn_frames = |order: [&str; 3], k: u64| -> Vec<Value> {
        order
            .iter()
            .map(|w| match *w {
                "reply" => json!({"id": k, "result": {"turn": {"id": format!("u{k}")}}}),
                "started" => nf("turn/started", json!({"turn": {"id": format!("u{k}")}})),
                "echo" => nf("item/started", json!({"item": {"type": "userMessage", "clientUserMessageId": format!("act-{k}")}})),
                _ => nf("x", json!({})),
            })
            .collect()
    };
    let build = |second: [&str; 3], join_reply: &str, starts: usize, times: &[Option<u64>]| {
        let mut fs = turn_frames(["reply", "started", "echo"], 1);
        fs.extend(turn_frames(second, 2));
        let from = fs.len();
        fs.push(json!({"id": 9, "result": {"turn": {"id": "ua"}}}));
        for _ in 0..starts {
            fs.push(nf("turn/started", json!({"turn": {"id": "ua"}})));
        }
        fs.push(json!({"id": 10, "result": {"turn": {"id": join_reply}}}));
        fs.push(turn_done("ua", "completed"));
        let turns = vec![(1, "act-1".to_string(), 0), (2, "act-2".to_string(), 3)];
        judge_m2(&fs, &turns, times, (10, "ua", from))
    };
    let ok = [Some(1), Some(2)];
    let base = build(["reply", "started", "echo"], "ua", 1, &ok);
    let n1 = "which frame names a turn first, 20 turns";
    let n2 = "write to echo, ms, 20 turns (scripted stream)";
    let n3 = "a turn/start into a running turn: its reply names the running turn";
    vec![
        row("m2", n1, "another order in one turn", verdict_of(&base, n1), verdict_of(&build(["echo", "reply", "started"], "ua", 1, &ok), n1), NotFound),
        row("m2", n1, "no turn/started of that turn", verdict_of(&base, n1), verdict_of(&build(["reply", "echo", "none"], "ua", 1, &ok), n1), Unknown),
        row("m2", n2, "one turn's echo not seen", verdict_of(&base, n2), verdict_of(&build(["reply", "started", "echo"], "ua", 1, &[Some(1), None]), n2), Unknown),
        row("m2", n3, "the reply names another turn", verdict_of(&base, n3), verdict_of(&build(["reply", "started", "echo"], "ub", 1, &ok), n3), NotFound),
        row("m2", n3, "a second turn/started", verdict_of(&base, n3), verdict_of(&build(["reply", "started", "echo"], "ua", 2, &ok), n3), NotFound),
    ]
}

// ---- M3 ---------------------------------------------------------------------------------

fn ev(v: Value) -> stream::Step {
    stream::Step::Event(v)
}

/// M3. Given: a streamed item of each kind that streams (agent message, reasoning summary,
/// reasoning text, command output, file change output, plan). Expected: the completed item
/// holds its deltas, byte for byte. 0.174.0: for the message, both reasonings and the plan the
/// deltas are the completed item; for command output the completed item holds the deltas in
/// order, but its first chunk came in no delta; file change output not triggered.
fn m3_streamed_items(case: &Case) {
    let q = stream::Queue::new();
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let pause = || stream::Step::Sleep(Duration::from_millis(60));
    let parts = ["Strea", "med wörd", "s ✓ ", "end."];
    let whole: String = parts.concat();
    // An agent message.
    let mut steps = vec![stream::created("resp_msg"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "role": "assistant", "id": "msg_s", "status": "in_progress", "content": []}}))];
    for p in parts {
        steps.push(ev(json!({"type": "response.output_text.delta", "item_id": "msg_s", "output_index": 0, "content_index": 0, "delta": p})));
        steps.push(pause());
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": stream::message("msg_s", &whole)})));
    steps.push(stream::completed("resp_msg"));
    q.push(Reply::Sse(steps));
    let msg = streamed_turn(&mut r, &t, "agent message", None);
    // Reasoning: a summary and its text.
    let mut steps = vec![stream::created("resp_rs"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "reasoning", "id": "rs_s", "summary": []}})), ev(json!({"type": "response.reasoning_summary_part.added", "item_id": "rs_s", "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": ""}}))];
    for p in parts {
        steps.push(ev(json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_s", "output_index": 0, "summary_index": 0, "delta": p})));
        steps.push(ev(json!({"type": "response.reasoning_text.delta", "item_id": "rs_s", "output_index": 0, "content_index": 0, "delta": p})));
        steps.push(pause());
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": {"type": "reasoning", "id": "rs_s", "summary": [{"type": "summary_text", "text": whole}], "content": [{"type": "reasoning_text", "text": whole}]}})));
    steps.extend(stream::item_steps(1, &stream::message("msg_after_rs", "done")));
    steps.push(stream::completed("resp_rs"));
    q.push(Reply::Sse(steps));
    let rs = streamed_turn(&mut r, &t, "reasoning", None);
    // A command's output, in the sandbox.
    q.call(stream::command("call_out", "for i in 1 2 3; do echo \"line $i ✓\"; sleep 0.2; done; printf 'end'"));
    let out = streamed_turn(&mut r, &t, "command output", None);
    // A file change's output: a patch the sandbox lets through.
    q.call(stream::add_file("call_patch", "streamed.txt"));
    let patch = streamed_turn(&mut r, &t, "file change output", None);
    // A plan: a proposed plan in plan mode.
    let plan = "<proposed_plan>\n# Plan\n- one ✓\n- two\n</proposed_plan>";
    let mut steps = vec![stream::created("resp_plan"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "role": "assistant", "id": "msg_plan", "status": "in_progress", "content": []}}))];
    for chunk in plan.as_bytes().chunks(9) {
        steps.push(ev(json!({"type": "response.output_text.delta", "item_id": "msg_plan", "output_index": 0, "content_index": 0, "delta": String::from_utf8_lossy(chunk)})));
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": stream::message("msg_plan", plan)})));
    steps.push(stream::completed("resp_plan"));
    q.push(Reply::Sse(steps));
    let mode = json!({"mode": "plan", "settings": {"model": "gpt-6.2-sol", "reasoning_effort": null, "developer_instructions": null}});
    let pl = streamed_turn(&mut r, &t, "plan", Some(mode));
    r.codex.close();
    let turns = [&msg, &rs, &rs, &out, &patch, &pl];
    for ((kind, methods, of), (frames, turn_id)) in m3_kinds().into_iter().zip(turns) {
        case.point(judge_streamed(kind, frames, turn_id, methods, of));
    }
}

/// The streamed kinds of M3: the delta methods and the text of the completed item.
type Of = fn(&Value) -> String;

fn m3_kinds() -> [(&'static str, &'static [&'static str], Of); 6] {
    [
        ("agent message", &["item/agentMessage/delta"], |i| i["text"].as_str().unwrap_or("").to_string()),
        ("reasoning summary", &["item/reasoning/summaryTextDelta"], |i| i["summary"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<String>()).unwrap_or_default()),
        ("reasoning text", &["item/reasoning/textDelta"], |i| i["content"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<String>()).unwrap_or_default()),
        ("command output", &["item/commandExecution/outputDelta"], |i| i["aggregatedOutput"].as_str().unwrap_or("").to_string()),
        ("file change output", &["item/fileChange/outputDelta"], |i| i.to_string()),
        ("plan", &["item/plan/delta"], |i| i["text"].as_str().unwrap_or("").to_string()),
    ]
}

/// One turn of M3: its frames and its id. A refused `turn/start` fails the case.
fn streamed_turn(r: &mut Run, t: &str, kind: &str, mode: Option<Value>) -> (Vec<Value>, String) {
    let m = r.codex.mark();
    let mut p = turn_params(t, kind, &format!("act-{}", kind.replace(' ', "-")));
    if let Some(mode) = mode {
        p["collaborationMode"] = mode;
    }
    let id = match r.codex.call("turn/start", p) {
        Ok(rep) => str_at(&rep, "/turn/id").to_string(),
        Err(e) => point::broken(format!("the {kind} turn/start: {e}")),
    };
    r.codex.turn_end(m, Some(&id), STEP).unwrap_or_else(|| point::broken(format!("the {kind} turn did not end")));
    (r.codex.frames()[m..].to_vec(), id)
}

/// A streamed item: its deltas (each with its text), grouped by the item each names, and each
/// group held, byte for byte and in order, by ITS completed item. Frames are named by id: a
/// delta or an item without one fails the case. No delta of the kind in a turn that ended is
/// "not triggered"; a delta without its text is a sign of another protocol: not found.
fn judge_streamed(kind: &str, frames: &[Value], turn_id: &str, methods: &[&str], of: fn(&Value) -> String) -> Point {
    let name = format!("{kind}: completed item holds its deltas byte for byte");
    let f = Frames(frames);
    let named = |x: &Value, at: &str| x.pointer(at).and_then(Value::as_str).filter(|s| !s.is_empty()).is_some();
    for (i, x) in f.all(0, |x| methods.contains(&method(x)) || method(x) == "item/started" || method(x) == "item/completed") {
        let at = if methods.contains(&method(x)) { "/params/itemId" } else { "/params/item/id" };
        if !named(x, at) {
            point::broken(format!("{kind}: frame {i} ({}) names no item", method(x)));
        }
    }
    let deltas = f.all(0, |x| methods.contains(&method(x)));
    let trigger = match (deltas.is_empty(), f.turn_end(turn_id)) {
        (false, _) => Seen::Yes(format!("{} deltas", deltas.len())),
        (true, Some(_)) => Seen::No("the turn ended with no delta of the kind".into()),
        (true, None) => Seen::NotSeen("no delta, no end".into()),
    };
    let mut groups: Vec<(&str, Vec<Option<&str>>)> = Vec::new();
    for (_, d) in &deltas {
        let id = str_at(d, "/params/itemId");
        let text = d.pointer("/params/delta").and_then(Value::as_str);
        match groups.iter_mut().find(|g| g.0 == id) {
            Some(g) => g.1.push(text),
            None => groups.push((id, vec![text])),
        }
    }
    let all_text = deltas.iter().all(|(_, d)| d.pointer("/params/delta").and_then(Value::as_str).is_some());
    let mut missing = Vec::new();
    let mut not_held = Vec::new();
    let mut whole = Vec::new();
    for (id, texts) in &groups {
        let Some(item) = f.item("completed", id).map(|(_, x)| x["params"]["item"].clone()) else {
            missing.push(id.to_string());
            continue;
        };
        let text = of(&item);
        let mut rest = text.as_str();
        let held = texts.iter().flatten().all(|d| match rest.find(d) {
            Some(k) => {
                rest = &rest[k + d.len()..];
                true
            }
            None => false,
        });
        if !held {
            not_held.push(id.to_string());
        }
        whole.push((id.to_string(), text == texts.iter().flatten().copied().collect::<String>()));
    }
    Point::new(name)
        .trigger("deltas of the kind", trigger)
        .part("every delta has its text", Seen::is(Some(all_text), format!("{} deltas of {} items", deltas.len(), groups.len())))
        .part("the completed item each group names", Seen::is(Some(missing.is_empty()), format!("not completed: {missing:?}")))
        .part("each item holds its own deltas in order", Seen::is(Some(missing.is_empty() && not_held.is_empty()), format!("not held: {not_held:?}")))
        .note(format!("the deltas are the whole of each item: {whole:?}"))
}

fn counter_m3() -> Vec<Counter> {
    let mut out = Vec::new();
    for (kind, methods, of) in m3_kinds() {
        if kind == "file change output" {
            continue;
        }
        let item = |t: &str| match kind {
            "reasoning summary" => json!({"id": "i1", "summary": [t]}),
            "reasoning text" => json!({"id": "i1", "content": [t]}),
            "command output" => json!({"id": "i1", "aggregatedOutput": t}),
            _ => json!({"id": "i1", "text": t}),
        };
        let frames = |deltas: Vec<Value>, whole: Option<&str>| {
            let mut v: Vec<Value> = deltas.into_iter().map(|d| nf(methods[0], json!({"itemId": "i1", "delta": d}))).collect();
            v.extend(whole.map(|t| nf("item/completed", json!({"item": item(t)}))));
            v.push(turn_done("u1", "completed"));
            v
        };
        let v = |f: Vec<Value>| judge_streamed(kind, &f, "u1", methods, of).verdict();
        let n = format!("{kind}: completed item holds its deltas byte for byte");
        let base = v(frames(vec![json!("ab"), json!("cd")], Some("abcd")));
        out.push(row("m3", &n, "the deltas without their text", base, v(frames(vec![Value::Null, Value::Null], Some("abcd"))), NotFound));
        out.push(row("m3", &n, "the item lacks a delta", base, v(frames(vec![json!("ab"), json!("cd")], Some("ab"))), NotFound));
        out.push(row("m3", &n, "no delta, the turn ended", base, v(frames(vec![], Some("abcd"))), Verdict::NotTriggered));
        // Two items' deltas; only the first item completed, holding both deltas' text.
        let two = vec![nf(methods[0], json!({"itemId": "i1", "delta": "a"})), nf(methods[0], json!({"itemId": "i2", "delta": "b"})), nf("item/completed", json!({"item": item("ab")})), turn_done("u1", "completed")];
        out.push(row("m3", &n, "a second item's delta, that item never completed", base, v(two), NotFound));
    }
    out
}


// ---- M4 ---------------------------------------------------------------------------------

/// The token a run puts in the tool shell's environment: a made-up value, no agent's.
const TOKEN: &str = "wrt_madeup_0b5e3c";

fn five(token: &str) -> Value {
    json!({"WORKRIVER_TOKEN": token, "WORKRIVER_AGENT": "measure/1/agent", "WORKRIVER_HOME": "/nonexistent/workriver-home", "WORKRIVER_PORT": "47999", "PATH": "/nonexistent/wr-bin:/usr/bin:/bin"})
}

/// M4. Given: a start whose configuration sets a made-up token in the tool shell's
/// environment, then a resume with it. Expected: the replies do not give the environment
/// back. 0.174.0: the token is in neither reply nor in any frame.
fn m4_environment_in_the_replies(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let cfg = json!({"config": {"shell_environment_policy.set": five(TOKEN)}});
    let start_reply = r.codex.call("thread/start", thread_params(&r.home, "user", cfg.clone())).unwrap_or_else(|e| point::broken(e));
    let t = str_at(&start_reply, "/thread/id").to_string();
    let m = r.codex.mark();
    let tid = turn(&mut r.codex, &t, "hello", "act-m4");
    r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    r.codex.close();
    let mut c = start(case, &r.home, true, &[]);
    let mut p = thread_params(&r.home, "user", cfg);
    p["threadId"] = json!(t);
    p["excludeTurns"] = json!(true);
    let resume_reply = c.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
    // Read after the app-server is closed and its pipes drained.
    let frames = c.close();
    for p in judge_m4(&start_reply, &resume_reply, &frames) {
        case.point(p);
    }
}

fn judge_m4(start: &Value, resume: &Value, resumed_frames: &[Value]) -> Vec<Point> {
    let has = |v: &Value| v.to_string().contains(TOKEN);
    vec![
        Point::new("thread/start's reply gives the environment back (the token)").part("the token in the reply", Seen::is(Some(has(start)), "the reply read whole")),
        Point::new("thread/resume's reply gives the environment back (the token)").part("the token in the reply", Seen::is(Some(has(resume)), "the reply read whole")),
        Point::new("the token in any frame of the resumed app-server").part("the token in a frame", Seen::is(Some(resumed_frames.iter().any(has)), format!("{} frames, read after the pipes were drained", resumed_frames.len()))),
    ]
}

fn counter_m4() -> Vec<Counter> {
    let clean = json!({"thread": {"id": "t1"}});
    let leak = json!({"thread": {"id": "t1"}, "env": {"WORKRIVER_TOKEN": TOKEN}});
    let n = |s: &Value, r: &Value, fs: &[Value], name: &str| verdict_of(&judge_m4(s, r, fs), name);
    let names = ["thread/start's reply gives the environment back (the token)", "thread/resume's reply gives the environment back (the token)", "the token in any frame of the resumed app-server"];
    vec![
        row("m4", names[0], "the start's reply has the token", n(&clean, &clean, &[], names[0]), n(&leak, &clean, &[], names[0]), Found),
        row("m4", names[1], "the resume's reply has the token", n(&clean, &clean, &[], names[1]), n(&clean, &leak, &[], names[1]), Found),
        row("m4", names[2], "a late notification has the token", n(&clean, &clean, &[clean.clone()], names[2]), n(&clean, &clean, &[clean.clone(), nf("thread/status/changed", leak.clone())], names[2]), Found),
    ]
}

// ---- M5 ---------------------------------------------------------------------------------

/// M5. Given: a tool command that writes `$CODEX_THREAD_ID`, at a start and after a restart
/// and a resume, and the system's read of the same process. Expected: it is the thread's id.
/// 0.174.0: it is, by both reads, both times.
fn m5_codex_thread_id(case: &Case) {
    let q = stream::Queue::new();
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    for (n, label) in [(1, "start"), (2, "resume")] {
        if n == 2 {
            let old = std::mem::replace(&mut r.codex, Codex::start(&case.binary, &r.home, &case.rec, &[]));
            old.close();
            r.codex.handshake(true);
            let mut p = thread_params(&r.home, "user", json!({}));
            p["threadId"] = json!(t);
            r.codex.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
        }
        let file = format!("w{n}.json");
        let gate = format!("g{n}");
        q.call(stream::command(&format!("call_m5_{n}"), &witness_cmd(&file, &gate)));
        let m = r.codex.mark();
        let tid = turn(&mut r.codex, &t, "witness", &format!("act-m5-{n}"));
        let w = witness(&r.home, &file, STEP).unwrap_or_else(|| point::broken("the witness did not report"));
        let sys = system_read(w["pid"].as_u64().unwrap() as u32, &["CODEX_THREAD_ID"]);
        case.rec.note("witness", json!({"self": w, "system": sys}));
        std::fs::write(r.home.work.join(&gate), "").unwrap();
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        case.point(judge_m5(label, &t, &w, &sys));
    }
    r.codex.close();
}

fn judge_m5(label: &str, thread: &str, own: &Value, sys: &Value) -> Point {
    Point::new(format!("CODEX_THREAD_ID equals the session in a tool's process ({label})"))
        .part("the tool's own read", Seen::eq(Some(own.pointer("/env/CODEX_THREAD_ID").and_then(Value::as_str).unwrap_or("(unset)")), thread))
        .part("the system's read", Seen::eq(sys_var(sys).map(|v| v.unwrap_or_else(|| "(unset)".into())), thread.to_string()))
}

fn counter_m5() -> Vec<Counter> {
    let own = |v: &str| json!({"env": {"CODEX_THREAD_ID": v}});
    let sys = |v: Value| json!({"values": v});
    let mut out = Vec::new();
    for label in ["start", "resume"] {
        let n = format!("CODEX_THREAD_ID equals the session in a tool's process ({label})");
        let base = judge_m5(label, "t1", &own("t1"), &sys(json!(["t1"]))).verdict();
        out.push(row("m5", &n, "another id in the tool", base, judge_m5(label, "t1", &own("t2"), &sys(json!(["t1"]))).verdict(), NotFound));
        out.push(row("m5", &n, "the system could not read it", base, judge_m5(label, "t1", &own("t1"), &sys(Value::Null)).verdict(), Unknown));
    }
    out
}

// ---- M6 ---------------------------------------------------------------------------------

/// M6. Given: ten commands, five that run at once and five after an approval, each writing
/// its shell's pid; the system's read of the group. Expected (4.3, decision 97): in each run
/// `processId` is the system's id of the command's process, the same at `item/started` and
/// `item/completed`, null at `item/started` only while an approval waits. 0.174.0: in every run
/// `processId` names neither the shell nor the command (a small number of its own); after an
/// approval it is null at `item/started`.
fn m6_process_id(case: &Case) {
    let q = stream::Queue::new();
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let mut rows = Vec::new();
    for n in 0..10 {
        let approved = n >= 5;
        let file = format!("p{n}.json");
        let gate = format!("pg{n}");
        let call_id = format!("call_m6_{n}");
        let mut item = stream::command(&call_id, &witness_cmd(&file, &gate));
        if approved {
            item = stream::function(&call_id, "exec_command", json!({"cmd": witness_cmd(&file, &gate), "login": false, "yield_time_ms": 30000, "sandbox_permissions": "require_escalated", "justification": "Allow the witness?"}));
        }
        q.call(item);
        let m = r.codex.mark();
        let tid = turn(&mut r.codex, &t, "witness", &format!("act-m6-{n}"));
        if approved {
            let (_, req) = r.codex.method(m, "item/commandExecution/requestApproval", STEP).unwrap_or_else(|| point::broken("no approval came"));
            r.codex.answer(&req["id"], json!({"decision": "accept"}));
        }
        let w = witness(&r.home, &file, STEP).unwrap_or_else(|| point::broken("the witness did not report"));
        let said = std::fs::read_to_string(r.home.work.join(format!("{file}.shell"))).unwrap_or_else(|e| point::broken(format!("run {n}: the shell's own id not read: {e}")));
        let shell: u32 = said.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or_else(|| point::broken(format!("run {n}: the shell's own id unreadable: {said:?}")));
        let under_shell = under(shell, r.codex.pid);
        std::fs::write(r.home.work.join(&gate), "").unwrap();
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        // This run's own frames are collected first: both item frames of its command.
        let fs = r.codex.frames();
        for stage in ["started", "completed"] {
            if Frames(&fs).find(m, |x| method(x) == format!("item/{stage}") && str_at(x, "/params/item/id") == call_id).is_none() {
                point::broken(format!("run {n}: no item/{stage} of its command"));
            }
        }
        rows.push(json!({"n": n, "approved": approved, "call": call_id, "from": m, "shell": shell, "command": w["pid"], "shell_under_app_server": under_shell}));
    }
    let frames = r.codex.close();
    case.rec.note("m6 rows", json!(rows));
    for row in &rows {
        case.point(judge_m6(&frames, row));
    }
}

/// The `processId` of an item frame, as a number (it is sent as a string).
fn process_id(frame: Option<&Value>) -> Option<u64> {
    let v = frame?.pointer("/params/item/processId")?;
    v.as_str().and_then(|s| s.parse().ok()).or(v.as_u64())
}

/// What `processId` of one item frame names: the frame missing, the field null or absent, the
/// shell, the command, or neither.
fn process_named(frame: Option<&Value>, row: &Value) -> &'static str {
    let Some(f) = frame else { return "no frame" };
    let v = f.pointer("/params/item/processId");
    let pid = v.and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or(v.as_u64()));
    match pid {
        None => "null",
        Some(p) if p == row["shell"].as_u64().unwrap_or(0) => "the shell",
        Some(p) if Some(p) == row["command"].as_u64() => "the command",
        Some(_) => "neither",
    }
}

/// One run of M6, from its own frames: the same process at both frames (or null at the start
/// while its approval waited), and that process the system's shell or command of the run.
fn judge_m6(frames: &[Value], row: &Value) -> Point {
    let f = Frames(frames);
    let call = row["call"].as_str().unwrap_or("");
    let from = row["from"].as_u64().unwrap_or(0) as usize;
    let started = f.find(from, |x| method(x) == "item/started" && str_at(x, "/params/item/id") == call).map(|x| x.1);
    let done = f.find(from, |x| method(x) == "item/completed" && str_at(x, "/params/item/id") == call).map(|x| x.1);
    let approved = row["approved"].as_bool() == Some(true);
    let mut p = Point::new(format!("processId, run {} ({})", row["n"], if approved { "after an approval" } else { "at once" }));
    p = if started.is_none() || done.is_none() {
        p.part("both item frames", Seen::NotSeen(format!("started {}, completed {}", started.is_some(), done.is_some())))
    } else if approved {
        p.part("null at item/started while its approval waited", Seen::eq(Some(process_id(started)), None))
    } else {
        p.part("the same process at item/started and item/completed", Seen::eq(Some(process_id(started)), process_id(done)))
    };
    let named = process_named(done, row);
    p.part("at item/completed: this system's id of the shell or the command", match named {
        "no frame" => Seen::NotSeen(named.into()),
        "the shell" | "the command" => Seen::Yes(named.into()),
        other => Seen::No(format!("{other}: {:?}", process_id(done))),
    })
    .part("the shell under the app-server", Seen::is(Some(row["shell_under_app_server"].as_bool() == Some(true)), "by the system's table"))
}

/// What one answered run of M13 to M15 collected: its frames, the request, its turn, the
/// working directory's files (name, content) and the requests the model's stream received.
struct Answer {
    frames: Vec<Value>,
    req: Value,
    turn_id: String,
    files: Vec<(String, String)>,
    calls: Vec<Value>,
    work: String,
}

fn counter_m6() -> Vec<Counter> {
    let mut out = Vec::new();
    for n in 0..10u64 {
        let approved = n >= 5;
        let r = json!({"n": n, "approved": approved, "call": "c", "from": 0, "shell": 500, "command": 501, "shell_under_app_server": true});
        let frames = |started: Value, done: Value| vec![nf("item/started", json!({"item": {"id": "c", "processId": started}})), nf("item/completed", json!({"item": {"id": "c", "processId": done}}))];
        let at_start = if approved { Value::Null } else { json!("19451") };
        let v = |f: Vec<Value>| judge_m6(&f, &r).verdict();
        let name = format!("processId, run {n} ({})", if approved { "after an approval" } else { "at once" });
        let base = v(frames(at_start.clone(), json!("19451")));
        let named = if approved { json!("501") } else { json!("500") };
        out.push(row("m6", &name, "processId the system's id", base, v(frames(if approved { Value::Null } else { named.clone() }, named.clone())), Found));
        out.push(row("m6", &name, "the item frames missing", base, v(vec![]), Unknown));
    }
    out
}

// ---- M7 ---------------------------------------------------------------------------------

/// The marker every run's app-server has, as the product's host gives it.
const MARKER: &str = "measure/1/marker";

fn mcp_table(name: &str, report: &Path, extra: &str) -> String {
    format!("[mcp_servers.{name}]\ncommand = \"{}\"\nargs = [\"--mcp-server\", \"{}\"]\n{extra}\n", std::env::current_exe().unwrap().display(), report.display())
}

/// M7. Given: two stdio MCP servers in the user's configuration, one with a marker forwarded
/// by the start's configuration, the other not; a start and a resume; each server reports its
/// environment, and the system reads it. Expected: the marker reaches the forwarded server
/// only. 0.174.0: as expected, at a start and at a resume, by both reads.
fn m7_marker_on_an_mcp_server(case: &Case) {
    let reports = tempfile::tempdir().unwrap();
    let (fwd, ctl) = (reports.path().join("forwarded.jsonl"), reports.path().join("control.jsonl"));
    let tables = format!("{}{}", mcp_table("witness", &fwd, ""), mcp_table("control", &ctl, ""));
    let stream = Stream::start(case.rec.clone(), once(vec![]));
    let home = Home::new(&case.rec, &stream.base_url(), "", "", &tables);
    case.rec.hide(reports.path().canonicalize().unwrap().to_str().unwrap(), "<reports>");
    let env = [("WORKRIVER_AGENT", MARKER)];
    let cfg = json!({"config": {"mcp_servers.witness.env_vars": ["WORKRIVER_AGENT"]}});
    let seen = |label: &str, at: usize| {
        for (name, path, forwarded) in [("witness", &fwd, true), ("control", &ctl, false)] {
            // A server that did not report its start within the bound is a run that could not
            // collect (the judge's "no report" stays for its counter-frames only).
            let rep = codex::until(STEP, || codex::mcp::reports(path).get(at).cloned()).unwrap_or_else(|| point::broken(format!("{name} ({label}): no report")));
            let pid = rep["pid"].as_u64().unwrap_or_else(|| point::broken(format!("{name} ({label}): a report with no pid: {rep}"))) as u32;
            let (rep, sys) = (Some(rep), Some(system_read(pid, &["WORKRIVER_AGENT"])));
            case.rec.note("mcp server", json!({"server": name, "label": label, "self": rep, "system": sys}));
            case.point(judge_m7(name, label, forwarded, rep.as_ref(), sys.as_ref()));
        }
    };
    let mut c = start(case, &home, true, &env);
    let t = thread_start(&mut c, thread_params(&home, "user", cfg.clone()));
    let m = c.mark();
    let tid = turn(&mut c, &t, "hello", "act-m7");
    c.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    seen("start", 0);
    c.close();
    let mut c = start(case, &home, true, &env);
    let mut p = thread_params(&home, "user", cfg);
    p["threadId"] = json!(t);
    c.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
    let m = c.mark();
    let tid = turn(&mut c, &t, "hello again", "act-m7-r");
    c.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    seen("resume", 1);
    c.close();
}

fn judge_m7(name: &str, label: &str, forwarded: bool, report: Option<&Value>, sys: Option<&Value>) -> Point {
    let point = Point::new(format!("{name} ({label}, {}): the marker in the server's environment", if forwarded { "forwarded" } else { "not forwarded" }));
    let Some(rep) = report else {
        return point.trigger("the server started and reported", Seen::NotSeen("no report".into())).part("-", Seen::NotSeen(String::new()));
    };
    let own = rep.pointer("/env/WORKRIVER_AGENT").and_then(Value::as_str);
    let by_system = sys.and_then(sys_var);
    point
        .part("its own read", Seen::is(Some(own == Some(MARKER)), format!("{own:?}")))
        .part("the system's read", Seen::is(by_system.as_ref().map(|v| v.as_deref() == Some(MARKER)), format!("{by_system:?}")))
}

fn counter_m7() -> Vec<Counter> {
    let rep = |v: Value| json!({"pid": 1, "env": {"WORKRIVER_AGENT": v}});
    let sys = |v: Value| json!({"values": [v]});
    let mut out = Vec::new();
    for label in ["start", "resume"] {
        for (name, forwarded) in [("witness", true), ("control", false)] {
            let n = format!("{name} ({label}, {}): the marker in the server's environment", if forwarded { "forwarded" } else { "not forwarded" });
            let v = |m: Value| judge_m7(name, label, forwarded, Some(&rep(m.clone())), Some(&sys(m))).verdict();
            let (seen, other) = if forwarded { (json!(MARKER), Value::Null) } else { (Value::Null, json!(MARKER)) };
            out.push(row("m7", &n, "the marker otherwise", v(seen), v(other), if forwarded { NotFound } else { Found }));
            out.push(row("m7", &n, "the server did not report", v(if forwarded { json!(MARKER) } else { Value::Null }), judge_m7(name, label, forwarded, None, None).verdict(), Unknown));
        }
    }
    out
}

// ---- M8 ---------------------------------------------------------------------------------

/// The model's call of the MCP server's tool, through the code tool as N2.0 made it.
fn mcp_ask_call() -> Value {
    json!({"type": "custom_tool_call", "id": "ctc_ask", "call_id": "call_ask", "name": "exec", "namespace": "functions", "input": "text(await tools.mcp__witness__ask({}))"})
}

pub fn question_call(call_id: &str, questions: Value) -> Value {
    stream::function(call_id, "request_user_input", json!({"questions": questions}))
}

pub fn shade_question() -> Value {
    json!([{"id": "shade", "header": "Shade", "question": "Which shade?", "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}])
}

const QUESTION_ON: &str = "default_mode_request_user_input = true";

/// `s` without spaces and escapes: an output to the model may hold JSON quoted twice over.
fn plain_text(s: &str) -> String {
    s.chars().filter(|c| *c != ' ' && *c != '\\').collect()
}

/// The outputs the model was given for `call_id`, in every request the stream received.
fn outputs_of(calls: &[Value], call_id: &str) -> Vec<String> {
    calls
        .iter()
        // Every body has its input list: `Stream::calls` fails the case otherwise.
        .flat_map(|b| b["input"].as_array().cloned().unwrap_or_default())
        .filter(|i| i["type"].as_str().is_some_and(|t| t.ends_with("_output")) && i["call_id"] == call_id)
        .map(|i| match &i["output"] {
            Value::String(s) => s.clone(),
            o => o.to_string(),
        })
        .collect()
}

/// M8. Given: an error reply to each server request a client can provoke: a question, an MCP
/// form (declined, and an error), a tool the client registered. Expected: each ends as a
/// failure the turn survives. 0.174.0: a question's error gives the model `{"answers":{}}`; an
/// MCP form's error reaches the server as `decline`, as a decline does; a registered tool's
/// error fails its item ("dynamic tool request failed") and its `serverRequest/resolved` was
/// not seen; the turn completes each time. The token refresh, the attestation and the two
/// legacy approvals cannot be provoked by a client: not measured, no point.
fn m8_error_replies(case: &Case) {
    let reports = tempfile::tempdir().unwrap();
    case.rec.hide(reports.path().canonicalize().unwrap().to_str().unwrap(), "<reports>");
    let mcp = mcp_table("witness", &reports.path().join("r.jsonl"), "default_tools_approval_mode = \"approve\"\ntool_timeout_sec = 20");
    let dynamic = json!({"dynamicTools": [{"type": "function", "name": "measure_count", "description": "Count a sample", "inputSchema": {"type": "object", "properties": {"value": {"type": "integer"}}}}]});
    // (label, the call, its call id, config, thread extra, the request's method, the reply)
    let runs: Vec<(&str, Value, &str, Config, Value, &str, Option<Value>)> = vec![
        ("a question, an error", question_call("call_q", shade_question()), "call_q", Config { features: QUESTION_ON, ..Default::default() }, json!({}), "item/tool/requestUserInput", None),
        ("an MCP form, declined", mcp_ask_call(), "call_ask", Config { tables: &mcp, ..Default::default() }, json!({}), "mcpServer/elicitation/request", Some(json!({"action": "decline"}))),
        ("an MCP form, an error", mcp_ask_call(), "call_ask", Config { tables: &mcp, ..Default::default() }, json!({}), "mcpServer/elicitation/request", None),
        ("a tool the client registered, an error", stream::function("call_dyn", "measure_count", json!({"value": 1})), "call_dyn", Config::default(), dynamic, "item/tool/call", None),
    ];
    for (label, call, call_id, cfg, extra, want, reply) in runs {
        let q = stream::Queue::new();
        q.call(call);
        let (mut r, _t, turn_id, m) = asked(case, &q, cfg, extra);
        // No request within the bound: the turn must then end by itself, its end read; either
        // way the turn's end is owed, or the case fails.
        let req = r.codex.request(m, STEP).map(|x| x.1);
        if let Some(req) = &req {
            match &reply {
                Some(v) if method(req) == want => r.codex.answer(&req["id"], v.clone()),
                _ => r.codex.answer_error(&req["id"], -32601, "not supported"),
            }
        }
        r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        std::thread::sleep(WINDOW);
        let frames = r.codex.close();
        // The MCP server's own faults (an answer it could not write or never got) fail the case.
        codex::mcp::reports(&reports.path().join("r.jsonl"));
        let outputs = outputs_of(&r.stream.calls(), call_id);
        for p in judge_m8(label, want, &frames, &turn_id, req.as_ref(), &outputs) {
            case.point(p);
        }
    }
}

/// What 0.174.0's error reply leads to, by kind: the item's status (None: no item checked), the
/// turn's status, and what the call's output to the model holds.
fn m8_expected(label: &str) -> (Option<&'static [&'static str]>, &'static str, &'static str) {
    match label {
        "a question, an error" => (None, "completed", "\"answers\":{}"),
        "a tool the client registered, an error" => (Some(&["failed"]), "completed", "dynamic tool request failed"),
        _ => (None, "completed", "\"action\":\"decline\""),
    }
}

fn judge_m8(label: &str, want: &str, frames: &[Value], turn_id: &str, req: Option<&Value>, outputs: &[String]) -> Vec<Point> {
    let f = Frames(frames);
    let trigger = match (req, f.turn_end(turn_id)) {
        (Some(q), _) => Seen::eq(Some(method(q)), want),
        (None, Some(_)) => Seen::No("the turn ended with no request".into()),
        (None, None) => Seen::NotSeen("no request, no end".into()),
    };
    let (item_status, turn_status, output) = m8_expected(label);
    let item = req.map(|q| if want == "item/tool/call" { str_at(q, "/params/callId").to_string() } else { str_at(q, "/params/itemId").to_string() });
    let id = req.map(|q| q["id"].clone()).unwrap_or(Value::Null);
    let a = point::answered(&f, &id, item.as_deref().zip(item_status), turn_id, turn_status);
    let given = Seen::is(Some(outputs.iter().any(|o| plain_text(o).contains(&plain_text(output)))), format!("{outputs:?}"));
    let mut p = Point::new(label).trigger("the request", trigger.clone());
    if let Some(i) = a.item {
        p = p.part("the item", i);
    }
    p = p.part("the turn", a.turn).part("the model is given", given);
    vec![p, Point::new(format!("{label}: serverRequest/resolved")).trigger("the request", trigger).part("resolved once, before the turn's end", a.resolved).part("once", a.resolved_once)]
}

fn counter_m8() -> Vec<Counter> {
    let mut out = Vec::new();
    let kinds: [(&str, &str, Value, &str); 4] = [
        ("a question, an error", "item/tool/requestUserInput", json!({"itemId": "call_q", "turnId": "u1"}), "{\"answers\":{}}"),
        ("an MCP form, declined", "mcpServer/elicitation/request", json!({"turnId": "u1"}), r#"{\"result\":{\"action\":\"decline\"}}"#),
        ("an MCP form, an error", "mcpServer/elicitation/request", json!({"turnId": "u1"}), r#"{\"result\":{\"action\":\"decline\"}}"#),
        ("a tool the client registered, an error", "item/tool/call", json!({"callId": "call_dyn", "turnId": "u1"}), "dynamic tool request failed"),
    ];
    for (label, want, params, told) in kinds {
        let req = rq(3, want, params);
        let tool = want == "item/tool/call";
        let frames = |resolved: usize, ended: bool| {
            let mut v = vec![req.clone()];
            v.extend((0..resolved).map(|_| resolved_of(3)));
            if tool {
                v.push(item_done("call_dyn", "dynamicToolCall", "failed"));
            }
            if ended {
                v.push(turn_done("u1", "completed"));
            }
            v
        };
        let base_resolved = if tool { 0 } else { 1 };
        let v = |f: Vec<Value>, o: &[String], n: &str| verdict_of(&judge_m8(label, want, &f, "u1", Some(&req), o), n);
        let given = vec![told.to_string()];
        out.push(row("m8", label, "the model told nothing", v(frames(base_resolved, true), &given, label), v(frames(base_resolved, true), &[], label), NotFound));
        out.push(row("m8", label, "the turn not ended", v(frames(base_resolved, true), &given, label), v(frames(base_resolved, false), &given, label), Unknown));
        let n = format!("{label}: serverRequest/resolved");
        if tool {
            out.push(row("m8", &n, "resolved twice", v(frames(0, true), &given, &n), v(frames(2, true), &given, &n), NotFound));
        } else {
            out.push(row("m8", &n, "no resolved", v(frames(1, true), &given, &n), v(frames(0, true), &given, &n), Unknown));
            out.push(row("m8", &n, "resolved twice", v(frames(1, true), &given, &n), v(frames(2, true), &given, &n), NotFound));
        }
    }
    out
}

// ---- M9 ---------------------------------------------------------------------------------

/// M9. Given: one model step with two commands that need approval. Expected: both requests
/// arrive before either is answered, two requests (two ids, two items), and each
/// `serverRequest/resolved` names its own, once. 0.174.0: as expected.
fn m9_two_approvals_at_once(case: &Case) {
    let q = stream::Queue::new();
    q.push(stream::items("resp_two", vec![stream::escalated("call_a", "/bin/echo a"), stream::escalated("call_b", "/bin/echo b")]));
    let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), json!({}));
    let first = r.codex.request(m, STEP).unwrap_or_else(|| point::broken("no request came"));
    // The second request is waited for within the window only: not seen there, the judge's
    // "both before either is answered" reads it as not seen (unknown), never as a verdict.
    let _ = r.codex.request(first.0 + 1, WINDOW);
    // Everything before this place came before either answer.
    let answered_at = r.codex.mark();
    let reqs: Vec<Value> = r.codex.frames()[m..answered_at].iter().filter(|f| f.get("id").is_some() && !method(f).is_empty()).cloned().collect();
    for q in &reqs {
        r.codex.answer(&q["id"], json!({"decision": "accept"}));
    }
    if reqs.len() == 1 {
        // The second came only after the first was answered.
        if let Some((_, s)) = r.codex.request(answered_at, STEP) {
            r.codex.answer(&s["id"], json!({"decision": "accept"}));
        }
    }
    r.codex.turn_end(answered_at, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    std::thread::sleep(Duration::from_secs(2));
    let frames = r.codex.close();
    for p in judge_m9(&frames, m, answered_at, &turn_id) {
        case.point(p);
    }
}

fn judge_m9(frames: &[Value], from: usize, answered_at: usize, turn_id: &str) -> Vec<Point> {
    let f = Frames(frames);
    let reqs = f.all(from, |x| method(x) == "item/commandExecution/requestApproval" && x.get("id").is_some());
    let before = reqs.iter().filter(|(i, _)| *i < answered_at).count();
    let ids: std::collections::BTreeSet<String> = reqs.iter().map(|(_, q)| q["id"].to_string()).collect();
    let items: std::collections::BTreeSet<&str> = reqs.iter().map(|(_, q)| str_at(q, "/params/itemId")).collect();
    let mut each = Point::new("each resolved names its own").part("two requests, two ids, two items", Seen::is(Some(reqs.len() == 2 && ids.len() == 2 && items.len() == 2), format!("{} requests, ids {ids:?}, items {items:?}", reqs.len())));
    for (_, q) in &reqs {
        let a = point::answered(&f, &q["id"], None, turn_id, "completed");
        each = each.part(&format!("request {} resolved", q["id"]), a.resolved).part(&format!("request {} once", q["id"]), a.resolved_once);
    }
    vec![
        Point::new("both arrive before either is answered").part("two requests before the answers", if before >= 2 { Seen::Yes(format!("{before}")) } else { Seen::NotSeen(format!("{before} within the window")) }),
        each,
    ]
}

fn counter_m9() -> Vec<Counter> {
    let req = |id: u64, item: &str| rq(id, "item/commandExecution/requestApproval", json!({"itemId": item, "turnId": "u1"}));
    let base = vec![req(0, "a"), req(1, "b"), resolved_of(0), resolved_of(1), turn_done("u1", "completed")];
    let n1 = "both arrive before either is answered";
    let n2 = "each resolved names its own";
    let v = |fs: &[Value], at: usize, n: &str| verdict_of(&judge_m9(fs, 0, at, "u1"), n);
    vec![
        row("m9", n1, "the second only after the first was answered", v(&base, 2, n1), v(&base, 1, n1), Unknown),
        row("m9", n2, "the first request duplicated, the second lost", v(&base, 2, n2), v(&[req(0, "a"), req(0, "a"), resolved_of(0), turn_done("u1", "completed")], 2, n2), NotFound),
        row("m9", n2, "no resolved for the second", v(&base, 2, n2), v(&[req(0, "a"), req(1, "b"), resolved_of(0), turn_done("u1", "completed")], 2, n2), Unknown),
        row("m9", n2, "one resolved twice", v(&base, 2, n2), v(&[req(0, "a"), req(1, "b"), resolved_of(0), resolved_of(0), resolved_of(1), turn_done("u1", "completed")], 2, n2), NotFound),
    ]
}

// ---- M10 --------------------------------------------------------------------------------

/// M10. Given: developer instructions at a start and at a resume, and a `turn/start` whose
/// text is a guide and then a delivery, after each; read where the scripted stream receives
/// the request. Expected (5.1): the start's instructions reach the model; the user message is
/// the text, whole, once. 0.174.0: as expected, after a start and after a resume; a resume's
/// developer instructions do not reach the model (the start's stay).
fn m10_what_the_model_is_given(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({"developerInstructions": M10_GUIDE_START})));
    let one = |r: &mut Run, label: &str| {
        let n = r.stream.calls().len();
        let m = r.codex.mark();
        let tid = turn(&mut r.codex, &t, M10_TEXT, &format!("act-m10-{}", label.replace(' ', "-")));
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        if r.stream.calls().len() <= n {
            point::broken("the turn's request did not reach the stream");
        }
        n
    };
    let a = one(&mut r, "after a start");
    r.codex.close();
    r.codex = start(case, &r.home, true, &[]);
    let mut p = thread_params(&r.home, "user", json!({"developerInstructions": M10_GUIDE_RESUME}));
    p["threadId"] = json!(t);
    r.codex.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
    let b = one(&mut r, "after a resume");
    r.codex.close();
    for p in judge_m10(&r.stream.calls(), a, b) {
        case.point(p);
    }
}

const M10_GUIDE_START: &str = "MEASURED-GUIDE-START: run workriver brief.";

const M10_GUIDE_RESUME: &str = "MEASURED-GUIDE-RESUME: another guide.";

const M10_TEXT: &str = "MEASURED-GUIDE-PROMPT: the guide, prepended.\n\nMEASURED-DELIVERY: the delivery's text, whole.";

fn judge_m10(calls: &[Value], after_start: usize, after_resume: usize) -> Vec<Point> {
    let texts = |n: usize, role: &str| stream::Call { n, body: calls[n].clone() }.texts(role);
    let whole_once = |n: usize, label: &str| {
        let users = texts(n, "user");
        // The history carries the earlier turns' messages: this turn's is the last, and it is
        // there once more than in the request before it.
        let before = if n == 0 { 0 } else { texts(n - 1, "user").iter().filter(|u| u.contains("MEASURED-")).count() };
        let parts = users.iter().filter(|u| u.contains("MEASURED-")).count();
        Point::new(format!("{label}: the user message is the text, whole, once")).part("the last user text is it", Seen::is(Some(users.last().map(String::as_str) == Some(M10_TEXT)), "")).part("once more than before", Seen::eq(Some(parts), before + 1))
    };
    let dev = |n: usize, g: &str| texts(n, "developer").iter().filter(|d| d.contains(g)).count();
    vec![
        Point::new("after a start: a developer message has \"MEASURED-GUIDE-START\"").part("one developer text carries it", Seen::eq(Some(dev(after_start, "MEASURED-GUIDE-START")), 1)),
        whole_once(after_start, "after a start"),
        whole_once(after_resume, "after a resume"),
        Point::new("after a resume: the resume's developerInstructions reach the model").part("a developer text carries it", Seen::is(Some(dev(after_resume, "MEASURED-GUIDE-RESUME") > 0), format!("the start's guide there: {}", dev(after_resume, "MEASURED-GUIDE-START") > 0))),
    ]
}

fn counter_m10() -> Vec<Counter> {
    let call = |dev: &[&str], users: &[&str]| {
        let mut input: Vec<Value> = dev.iter().map(|d| json!({"type": "message", "role": "developer", "content": [{"type": "input_text", "text": d}]})).collect();
        input.extend(users.iter().map(|u| json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": u}]})));
        json!({"input": input})
    };
    let n1 = "after a start: a developer message has \"MEASURED-GUIDE-START\"";
    let n2 = "after a start: the user message is the text, whole, once";
    let n3 = "after a resume: the user message is the text, whole, once";
    let n4 = "after a resume: the resume's developerInstructions reach the model";
    let v = |calls: Vec<Value>, name: &str| verdict_of(&judge_m10(&calls, 0, 1), name);
    let base = || vec![call(&[M10_GUIDE_START], &[M10_TEXT]), call(&[M10_GUIDE_START], &[M10_TEXT, M10_TEXT])];
    vec![
        row("m10", n1, "the guide not given", v(base(), n1), v(vec![call(&[], &[M10_TEXT]), base()[1].clone()], n1), NotFound),
        row("m10", n2, "the text split in two", v(base(), n2), v(vec![call(&[M10_GUIDE_START], &["MEASURED-GUIDE-PROMPT: the guide, prepended.", "MEASURED-DELIVERY: the delivery's text, whole."]), base()[1].clone()], n2), NotFound),
        row("m10", n3, "the text not given after the resume", v(base(), n3), v(vec![base()[0].clone(), call(&[M10_GUIDE_START], &[M10_TEXT])], n3), NotFound),
        row("m10", n4, "the resume's guide given", v(base(), n4), v(vec![base()[0].clone(), call(&[M10_GUIDE_START, M10_GUIDE_RESUME], &[M10_TEXT, M10_TEXT])], n4), Found),
    ]
}

// ---- M12 --------------------------------------------------------------------------------

/// M12. Given: the model's stream answers 429 `usage_limit_reached`; then
/// `account/rateLimits/read` with no account. Expected: the user message's echo before the
/// usage error, an error of the turn classed `usageLimitExceeded`, the turn failed. 0.174.0:
/// as expected; the read is refused ("codex account authentication required to read rate
/// limits").
fn m12_usage_limit(case: &Case) {
    let script: Script = Box::new(|_c: &Call| Reply::Status(429, json!({"error": {"type": "usage_limit_reached", "message": "scripted quota", "resets_at": 1900000000, "plan_type": "plus"}})));
    let mut r = run(case, script, Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let m = r.codex.mark();
    let id = turn(&mut r.codex, &t, "hello", "act-m12");
    r.codex.turn_end(m, Some(&id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    let read = r.codex.call("account/rateLimits/read", json!({}));
    let frames = r.codex.close();
    for p in judge_m12(&frames, m, &id, &read) {
        case.point(p);
    }
}

fn judge_m12(frames: &[Value], from: usize, turn_id: &str, read: &Result<Value, Value>) -> Vec<Point> {
    let f = Frames(frames);
    let e = echo_in(&f, from, "act-m12");
    let err = f.find(from, |x| method(x) == "error" && str_at(x, "/params/turnId") == turn_id);
    vec![
        Point::new("the echo before the usage error")
            .part("the echo, then the turn's error", Seen::before(e, err.map(|x| x.0)))
            .part("classed usageLimitExceeded", Seen::eq(err.map(|x| str_at(x.1, "/params/error/codexErrorInfo")), "usageLimitExceeded"))
            .part("the turn failed", Seen::eq(f.turn_end(turn_id).map(|x| x.1), "failed")),
        Point::new("account/rateLimits/read with no account").part("refused for want of an account", Seen::is(Some(read.as_ref().err().and_then(|e| e["message"].as_str()).is_some_and(|m| m.contains("authentication required"))), format!("{read:?}"))),
    ]
}

fn counter_m12() -> Vec<Counter> {
    let echo = nf("item/started", json!({"item": {"type": "userMessage", "clientUserMessageId": "act-m12"}}));
    let error = |info: &str| nf("error", json!({"turnId": "u1", "error": {"message": "x", "codexErrorInfo": info}}));
    let refused: Result<Value, Value> = Err(json!({"message": "codex account authentication required to read rate limits"}));
    let n1 = "the echo before the usage error";
    let n2 = "account/rateLimits/read with no account";
    let v = |fs: Vec<Value>, read: &Result<Value, Value>, name: &str| verdict_of(&judge_m12(&fs, 0, "u1", read), name);
    let base = vec![echo.clone(), error("usageLimitExceeded"), turn_done("u1", "failed")];
    vec![
        row("m12", n1, "another error class", v(base.clone(), &refused, n1), v(vec![echo.clone(), error("other"), turn_done("u1", "failed")], &refused, n1), NotFound),
        row("m12", n1, "the error before the echo", v(base.clone(), &refused, n1), v(vec![error("usageLimitExceeded"), echo.clone(), turn_done("u1", "failed")], &refused, n1), NotFound),
        row("m12", n2, "the read answered", v(base.clone(), &refused, n2), v(base, &Ok(json!({"rateLimits": {}})), n2), NotFound),
    ]
}

/// A synthetic answered run of M13 to M15: the request, resolved once, the item (if any), the
/// turn, the files and the call's output to the model.
fn answer_of(req: Value, item: Option<Value>, turn: &str, files: &[(&str, &str)], output: Option<&str>) -> Answer {
    let mut frames = vec![req.clone(), resolved_of(4)];
    frames.extend(item.map(|i| nf("item/completed", json!({"item": i}))));
    frames.push(turn_done("u1", turn));
    let calls = output.map(|o| vec![json!({"input": [{"type": "function_call_output", "call_id": "call_perm", "output": o}]})]).unwrap_or_default();
    Answer { frames, req, turn_id: "u1".into(), files: files.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), calls, work: "/w".into() }
}

// ---- M11 --------------------------------------------------------------------------------

/// M11. Given: every frame of the run (the cases before it, and its own session, feature list
/// and turn). Expected (4.1): the largest within the line reader's bound, 64 MiB. 0.174.0: the
/// largest was a reply to `experimentalFeature/list`, 35,885 bytes, in a full run.
fn m11_largest_frame(case: &Case) {
    // Its own frames first, so that run alone it measures something: a session, the feature
    // list (the largest reply 0.174.0 sent in any case), a turn.
    let mut r = run(case, once(vec![]), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    r.codex.call("experimentalFeature/list", json!({"threadId": t})).unwrap_or_else(|e| point::broken(e));
    let m = r.codex.mark();
    let tid = turn(&mut r.codex, &t, "hello", "act-m11");
    r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    r.codex.close();
    let (bytes, what) = codex::LARGEST.lock().unwrap().clone();
    case.point(judge_m11(bytes, &what));
}

fn judge_m11(bytes: usize, what: &str) -> Point {
    Point::new("the largest frame of the run is within the line reader's bound").part("within the bound", Seen::is(if bytes == 0 { None } else { Some(bytes <= LINE_BOUND) }, format!("{bytes} bytes ({what}); the bound {LINE_BOUND}")))
}

fn counter_m11() -> Vec<Counter> {
    let name = "the largest frame of the run is within the line reader's bound";
    vec![row("m11", name, "a frame over the bound", judge_m11(35885, "a reply").verdict(), judge_m11(LINE_BOUND + 1, "a reply").verdict(), NotFound)]
}

/// The line reader's bound on one frame of the harness (sidecar.md 4.1; the sidecar's
/// `host::harness::LINE`, private to the product).
const LINE_BOUND: usize = 64 * 1024 * 1024;

// ---- M13 to M16 -------------------------------------------------------------------------

/// What one answer of M13 to M15 is expected to lead to (6.2: the turn goes on as the answer
/// says): the item's allowed endings (None: no item checked) and the turn's status.
fn answer_expected(option: &str) -> (Option<&'static [&'static str]>, &'static str) {
    match option {
        "accept" | "acceptForSession" | "acceptWithExecpolicyAmendment" => (Some(&["completed"]), "completed"),
        "decline" => (Some(&["declined"]), "completed"),
        // Cancel ends the turn; the item is not run.
        "cancel" => (Some(&["declined", point::NONE]), "interrupted"),
        _ => (None, "completed"),
    }
}

/// One run per answer: the call (made once the run's directory exists), the request, the
/// answer, the frames to the turn's end and a window after it.
fn answered(case: &Case, call: impl Fn(&Home) -> Value, cfg: Config, extra: Value, answer: impl Fn(&Value) -> Value) -> Answer {
    let q = stream::Queue::new();
    let stream_ = Stream::start(case.rec.clone(), q.script());
    let home = Home::new(&case.rec, &stream_.base_url(), cfg.top, cfg.features, cfg.tables);
    q.call(call(&home));
    let mut c = start(case, &home, true, &[]);
    let t = thread_start(&mut c, thread_params(&home, "user", extra));
    let m = c.mark();
    let turn_id = turn(&mut c, &t, "go", "act-1");
    let (_, req) = c.request(m, STEP).unwrap_or_else(|| point::broken(format!("no request; outline {:?}", outline(&c, m))));
    c.answer(&req["id"], answer(&req));
    c.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    std::thread::sleep(WINDOW);
    let files = work_files(&home);
    let frames = c.close();
    Answer { frames, req, turn_id, files, calls: stream_.calls(), work: home.work_str() }
}

/// The files of the run's working directory and their contents. Every entry is read: an
/// entry, a type or a file that cannot be read fails the case (a file missed is not a file
/// not written).
fn work_files(home: &Home) -> Vec<(String, String)> {
    let dir = std::fs::read_dir(&home.work).unwrap_or_else(|e| point::broken(format!("the working directory: {e}")));
    let mut out = Vec::new();
    for e in dir {
        let e = e.unwrap_or_else(|e| point::broken(format!("an entry of the working directory: {e}")));
        let ty = e.file_type().unwrap_or_else(|x| point::broken(format!("{:?}: {x}", e.file_name())));
        if !ty.is_file() {
            continue;
        }
        let name = e.file_name().into_string().unwrap_or_else(|n| point::broken(format!("a file name not UTF-8: {n:?}")));
        let text = std::fs::read_to_string(e.path()).unwrap_or_else(|x| point::broken(format!("{name}: {x}")));
        out.push((name, text));
    }
    out
}

/// What an answered approval acts on, read as the thing itself.
enum Effect {
    /// `/bin/echo m13`: its own output in its completed item.
    Command,
    /// `approved.txt` added with `measured`: the item's changes and the file on disk.
    File,
    /// Reading the working directory: what the model is told was granted.
    Permissions { scope: &'static str, grant: bool },
}

/// An answered approval: the request of `want`, resolved once before the turn's end, its item
/// and its turn as `answer_expected` says of `option`, and the effect itself: done when the
/// answer allows it, not done when it does not.
fn judge_answered(label: &str, want: &str, option: &str, a: &Answer, effect: &Effect) -> Point {
    let f = Frames(&a.frames);
    let req = &a.req;
    let (item, turn_status) = answer_expected(option);
    let item_id = str_at(req, "/params/itemId");
    let r = point::answered(&f, &req["id"], item.map(|s| (item_id, s)), &a.turn_id, turn_status);
    let mut p = Point::new(label).trigger("the request", Seen::eq(Some(method(req)), want)).part("the request names the turn", Seen::eq(req.pointer("/params/turnId").and_then(Value::as_str), a.turn_id.as_str()));
    p = p.part("resolved before the turn's end", r.resolved).part("resolved once", r.resolved_once);
    if let Some(i) = r.item {
        p = p.part("the item", i);
    }
    p = p.part("the turn", r.turn);
    let allowed = option.starts_with("accept");
    let done = f.item("completed", item_id).map(|x| &x.1["params"]["item"]);
    let ended = f.turn_end(&a.turn_id).is_some();
    match effect {
        Effect::Command => {
            let out = done.map(|i| i["aggregatedOutput"].as_str().unwrap_or("").to_string());
            if allowed {
                p.part("the command's own output", Seen::is(out.as_ref().map(|o| o.contains("m13")), format!("{out:?}")))
            } else {
                p.part("the command did not run: no output", Seen::is(if out.is_some() || ended { Some(out.as_deref().unwrap_or("").is_empty()) } else { None }, format!("{out:?}")))
            }
        }
        Effect::File => {
            let on_disk = a.files.iter().find(|(n, _)| n == "approved.txt").map(|(_, c)| c.as_str());
            if allowed {
                let changes = done.map(|i| i["changes"].clone());
                let one = changes.as_ref().map(|c| c.as_array().is_some_and(|c| c.len() == 1 && str_at(&c[0], "/path").ends_with("/approved.txt") && str_at(&c[0], "/kind/type") == "add" && str_at(&c[0], "/diff") == "measured\n"));
                p.part("the item's changes: the file added, its content", Seen::is(one, format!("{changes:?}"))).part("the file on disk, its content (read after the turn's end)", Seen::is(Some(on_disk == Some("measured\n")), format!("{on_disk:?}")))
            } else {
                p.part("the file not written", Seen::is(Some(on_disk.is_none()), format!("{on_disk:?}")))
            }
        }
        Effect::Permissions { scope, grant } => {
            let asks = req.pointer("/params/permissions/fileSystem/read").and_then(Value::as_array).is_some_and(|r| r.iter().any(|d| d.as_str() == Some(&a.work)));
            let told = outputs_of(&a.calls, "call_perm").first().and_then(|o| serde_json::from_str::<Value>(o).ok());
            let given = told.as_ref().map(|t| {
                let read = t.pointer("/permissions/file_system/read");
                let as_given = if *grant { read == Some(&json!([a.work])) } else { t.pointer("/permissions/file_system").is_some_and(Value::is_null) };
                as_given && t["scope"] == *scope
            });
            p.part("the request asks to read the working directory", Seen::is(Some(asks), ""))
                .part("the model is told what was granted, and for how long", Seen::is(given, format!("{told:?}")))
        }
    }
}

fn counter_answered() -> Vec<Counter> {
    let mut out = Vec::new();
    // M13: commands.
    let w = "item/commandExecution/requestApproval";
    let req = rq(4, w, json!({"itemId": "c", "turnId": "u1", "availableDecisions": ["accept", {"acceptWithExecpolicyAmendment": {}}, "cancel"]}));
    let cmd = |status: &str, output: &str| json!({"id": "c", "status": status, "aggregatedOutput": output});
    out.push(row("m13", "probe: the options offered", "cancel not offered", judge_probe(&req, w).verdict(), judge_probe(&rq(4, w, json!({"availableDecisions": ["accept"]})), w).verdict(), NotFound));
    for opt in ["accept", "acceptWithExecpolicyAmendment", "cancel"] {
        let n = format!("command, {opt}");
        let ran = opt != "cancel";
        let turn = if ran { "completed" } else { "interrupted" };
        let v = |a: Answer| judge_answered(&n, w, opt, &a, &Effect::Command).verdict();
        let base = v(answer_of(req.clone(), Some(cmd(if ran { "completed" } else { "declined" }, if ran { "m13\n" } else { "" })), turn, &[], None));
        if ran {
            out.push(row("m13", &n, "accepted but the command printed nothing", base, v(answer_of(req.clone(), Some(cmd("completed", "")), turn, &[], None)), NotFound));
            out.push(row("m13", &n, "accepted but the item declined", base, v(answer_of(req.clone(), Some(cmd("declined", "")), turn, &[], None)), NotFound));
        } else {
            out.push(row("m13", &n, "cancelled but the command ran", base, v(answer_of(req.clone(), Some(cmd("completed", "m13\n")), turn, &[], None)), NotFound));
            out.push(row("m13", &n, "cancelled but the turn completed", base, v(answer_of(req.clone(), Some(cmd("declined", "")), "completed", &[], None)), NotFound));
        }
    }
    // M14: files.
    let w = "item/fileChange/requestApproval";
    let req = rq(4, w, json!({"itemId": "f", "turnId": "u1"}));
    let change = |diff: &str| json!([{"path": "/w/approved.txt", "kind": {"type": "add"}, "diff": diff}]);
    let file = |status: &str, changes: Value| json!({"id": "f", "status": status, "changes": changes});
    for opt in ["accept", "acceptForSession", "decline", "cancel"] {
        let n = format!("file, {opt}");
        let v = |a: Answer| judge_answered(&n, w, opt, &a, &Effect::File).verdict();
        match opt {
            "decline" | "cancel" => {
                let item = if opt == "decline" { Some(file("declined", change("measured\n"))) } else { None };
                let turn = if opt == "decline" { "completed" } else { "interrupted" };
                let base = v(answer_of(req.clone(), item.clone(), turn, &[], None));
                out.push(row("m14", &n, "refused but the file written", base, v(answer_of(req.clone(), item, turn, &[("approved.txt", "measured\n")], None)), NotFound));
            }
            _ => {
                let on_disk = [("approved.txt", "measured\n")];
                let base = v(answer_of(req.clone(), Some(file("completed", change("measured\n"))), "completed", &on_disk, None));
                out.push(row("m14", &n, "accepted, the item's changes empty", base, v(answer_of(req.clone(), Some(file("completed", json!([]))), "completed", &on_disk, None)), NotFound));
                out.push(row("m14", &n, "accepted, the file not on disk", base, v(answer_of(req.clone(), Some(file("completed", change("measured\n"))), "completed", &[], None)), NotFound));
            }
        }
    }
    // M15: permissions.
    let w = "item/permissions/requestApproval";
    let req = rq(4, w, json!({"itemId": "p", "turnId": "u1", "permissions": {"fileSystem": {"read": ["/w"]}}}));
    let told = |read: Value, scope: &str| json!({"permissions": {"network": null, "file_system": read}, "scope": scope}).to_string();
    for (n, scope, grant) in [("permissions, grant for the turn", "turn", true), ("permissions, grant for the session", "session", true), ("permissions, denial", "turn", false)] {
        let e = Effect::Permissions { scope, grant };
        let v = |r: Value, o: Option<String>| judge_answered(n, w, "permissions", &answer_of(r, None, "completed", &[], o.as_deref()), &e).verdict();
        let as_told = if grant { told(json!({"read": ["/w"]}), scope) } else { told(Value::Null, "turn") };
        let other = if grant { told(Value::Null, scope) } else { told(json!({"read": ["/w"]}), "turn") };
        out.push(row("m15", n, "the model told otherwise", v(req.clone(), Some(as_told.clone())), v(req.clone(), Some(other)), NotFound));
        out.push(row("m15", n, "the request asks for nothing", v(req.clone(), Some(as_told.clone())), v(rq(4, w, json!({"itemId": "p", "turnId": "u1", "permissions": {}})), Some(as_told)), NotFound));
    }
    out
}

/// M13. Given: a command approval, answered once with each option it offers. Expected (6.2):
/// each answer is resolved once before the turn's end, the turn goes on as the answer says
/// (`answer_expected`), and the command runs (its own output) only when accepted. 0.174.0:
/// offers `accept`, `acceptWithExecpolicyAmendment`, `cancel`, each as expected; `decline` and
/// `acceptForSession` are not offered (not triggered: baseline only).
fn m13_command_approval_answered(case: &Case) {
    let w = "item/commandExecution/requestApproval";
    let call = |_: &Home| stream::escalated("call_cmd", "/bin/echo m13");
    let probe = answered(case, call, Config::default(), json!({}), |_| json!({"decision": "cancel"}));
    let offered = probe.req["params"]["availableDecisions"].as_array().cloned().unwrap_or_default();
    let names = decision_names(&probe.req).unwrap_or_default();
    case.point(judge_probe(&probe.req, w));
    case.point(judge_answered("command, cancel", w, "cancel", &probe, &Effect::Command));
    for opt in ["accept", "acceptForSession", "acceptWithExecpolicyAmendment", "decline"] {
        let Some(k) = names.iter().position(|n| n == opt) else {
            case.point(Point::new(format!("command, {opt}")).trigger("the option offered", Seen::No(format!("offered {names:?}"))).part("-", Seen::NotSeen(String::new())));
            continue;
        };
        let decision = offered[k].clone();
        let a = answered(case, call, Config::default(), json!({}), |_| json!({"decision": decision}));
        case.point(judge_answered(&format!("command, {opt}"), w, opt, &a, &Effect::Command));
    }
}

fn judge_probe(req: &Value, want: &str) -> Point {
    Point::new("probe: the options offered").trigger("the request", Seen::eq(Some(method(req)), want)).part("the options", Seen::eq(decision_names(req), OFFERED.iter().map(|s| s.to_string()).collect()))
}

/// M14. Given: a file approval under a read-only sandbox, answered `accept`,
/// `acceptForSession`, `decline`, `cancel`. Expected (6.2): as for commands; the file is
/// written (the item's changes name it with its content, and it is on disk) only when
/// accepted. 0.174.0: as expected; cancel ends the turn with no `item/completed`.
fn m14_file_approval_answered(case: &Case) {
    let w = "item/fileChange/requestApproval";
    for opt in ["accept", "acceptForSession", "decline", "cancel"] {
        let a = answered(case, |_| stream::add_file("call_file", "approved.txt"), Config::default(), json!({"sandbox": "read-only"}), |_| json!({"decision": opt}));
        case.point(judge_answered(&format!("file, {opt}"), w, opt, &a, &Effect::File));
    }
}

/// M15. Given: a permissions approval to read the working directory, answered with a grant
/// for the turn, for the session, and a denial (no permissions, for the turn). Expected:
/// resolved once before the turn's end, the turn goes on (completed), and the model is told
/// exactly what was granted, for how long. There is no item. 0.174.0: as expected, all three.
fn m15_permissions_approval_answered(case: &Case) {
    let cfg = || Config { features: "request_permissions_tool = true", ..Default::default() };
    for (label, scope, grant) in [("permissions, grant for the turn", "turn", true), ("permissions, grant for the session", "session", true), ("permissions, denial", "turn", false)] {
        let call = |h: &Home| stream::function("call_perm", "request_permissions", json!({"reason": "Read the measured directory", "permissions": {"file_system": {"read": [h.work_str()]}}}));
        let a = answered(case, call, cfg(), json!({}), |req| json!({"permissions": if grant { req["params"]["permissions"].clone() } else { json!({}) }, "scope": scope}));
        case.point(judge_answered(label, "item/permissions/requestApproval", "permissions", &a, &Effect::Permissions { scope, grant }));
    }
}

/// M16. Given: a command that needs the network under the sandbox: curl to a listener the
/// test starts on 127.0.0.1 (no other host); and the same command in a thread with full
/// access, the positive control. Expected: Codex asks, offering `applyNetworkPolicyAmendment`.
/// 0.174.0: not triggered (baseline only): no request; the command ran and failed, the
/// listener got no connection, while the same command with full access reached it.
fn m16_amend_network(case: &Case) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (h, s) = (hits.clone(), stop.clone());
    // What the listener could not accept: a connection lost there is not "no connection".
    let server = std::thread::spawn(move || -> Vec<String> {
        let mut faults = Vec::new();
        for conn in listener.incoming() {
            if s.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            match conn {
                Ok(mut c) => {
                    h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    // The connection is counted; whether curl reads this reply changes no count.
                    let _ = std::io::Write::write_all(&mut c, b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
                Err(e) => faults.push(e.to_string()),
            }
        }
        faults
    });
    let count = || hits.load(std::sync::atomic::Ordering::SeqCst);
    let probe = format!("/usr/bin/curl -sS -m 5 -o /dev/null http://127.0.0.1:{port}/");
    let q = stream::Queue::new();
    q.call(stream::command("call_net", &probe));
    let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), json!({}));
    if let Some((_, f)) = r.codex.request(m, WINDOW) {
        r.codex.answer(&f["id"], json!({"decision": "cancel"}));
    }
    let (end, _) = r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    // The request as the frames have it up to the turn's end, not only within the wait.
    let req = Frames(&r.codex.frames()[..=end]).find(m, |x| x.get("id").is_some() && x.get("method").is_some()).map(|x| x.1.clone());
    let blocked_hits = count();
    // The control: the same command where the network is allowed.
    q.call(stream::command("call_net_allowed", &probe));
    let t2 = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({"sandbox": "danger-full-access"})));
    let m2 = r.codex.mark();
    let control_turn = turn(&mut r.codex, &t2, "go", "act-m16-control");
    r.codex.turn_end(m2, Some(&control_turn), STEP).unwrap_or_else(|| point::broken("the control's turn did not end"));
    let frames = r.codex.close();
    let control_exit = Frames(&frames).item("completed", "call_net_allowed").and_then(|x| x.1.pointer("/params/item/exitCode")).and_then(Value::as_i64);
    let control = (control_exit, count() - blocked_hits);
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    // Only wakes the listener to see the stop: if it cannot connect the join below waits, and
    // the run's bound ends it.
    let _ = std::net::TcpStream::connect(("127.0.0.1", port));
    let faults = server.join().unwrap_or_else(|_| point::broken("the listener's thread panicked"));
    if !faults.is_empty() {
        point::broken(format!("the listener could not accept: {faults:?}"));
    }
    if control.0 != Some(0) || control.1 == 0 {
        point::broken(format!("the probe does not reach the listener even with full access: exit {:?}, connections {}", control.0, control.1));
    }
    for p in judge_m16(&frames, &turn_id, req.as_ref(), blocked_hits, Some(control)) {
        case.point(p);
    }
}

fn judge_m16(frames: &[Value], turn_id: &str, req: Option<&Value>, hits: usize, control: Option<(Option<i64>, usize)>) -> Vec<Point> {
    let f = Frames(frames);
    let ended = f.turn_end(turn_id).is_some();
    let item = f.item("completed", "call_net").map(|x| x.1);
    let exit = item.and_then(|i| i.pointer("/params/item/exitCode")).and_then(Value::as_i64);
    let asked = match (req, ended) {
        (Some(q), _) => Seen::Yes(method(q).to_string()),
        (None, true) => Seen::No(format!("the turn ended with no request; the command {}; the listener's connections {hits}", match (item, exit) { (None, _) => "not executed (no item/completed)".to_string(), (Some(_), e) => format!("executed, exit {e:?}") })),
        (None, false) => Seen::NotSeen("no request, no end".into()),
    };
    let offered = req.and_then(decision_names);
    let not_asked = match &asked {
        Seen::Yes(m) => Seen::No(format!("a request came: {m}")),
        Seen::No(_) => Seen::Yes("no request up to the turn's end".into()),
        Seen::NotSeen(w) => Seen::NotSeen(w.clone()),
    };
    vec![
        Point::new("applyNetworkPolicyAmendment offered").trigger("a request", asked).part("offered", Seen::is(offered.as_ref().map(|o| o.iter().any(|n| n == "applyNetworkPolicyAmendment")), format!("{offered:?}"))),
        Point::new("without a request, the sandbox kept the command off the network")
            .trigger("no request", not_asked)
            .part("the same probe reaches the listener when allowed", Seen::is(control.map(|(e, h)| e == Some(0) && h > 0), format!("{control:?}")))
            .part("the command executed (its item completed)", Seen::is(if ended { Some(item.is_some()) } else { None }, format!("{:?}", item.map(|i| str_at(i, "/params/item/status")))))
            .part("curl failed", Seen::is(exit.map(|e| e != 0), format!("exit {exit:?}")))
            .part("the listener got no connection", Seen::eq(Some(hits), 0)),
    ]
}

fn counter_m16() -> Vec<Counter> {
    let done = |exit: i64| nf("item/completed", json!({"item": {"id": "call_net", "status": "failed", "exitCode": exit}}));
    let name = "without a request, the sandbox kept the command off the network";
    let v = |f: Vec<Value>, hits: usize, control: Option<(Option<i64>, usize)>| verdict_of(&judge_m16(&f, "u1", None, hits, control), name);
    let ok = Some((Some(0), 1));
    let base = v(vec![done(7), turn_done("u1", "completed")], 0, ok);
    vec![
        row("m16", name, "curl reached the listener", base, v(vec![done(0), turn_done("u1", "completed")], 1, ok), NotFound),
        row("m16", name, "the command not executed", base, v(vec![turn_done("u1", "completed")], 0, ok), NotFound),
        row("m16", name, "the probe fails when allowed too", base, v(vec![done(127), turn_done("u1", "completed")], 0, Some((Some(127), 0))), NotFound),
        row("m16", name, "a request came", base, verdict_of(&judge_m16(&[turn_done("u1", "completed")], "u1", Some(&rq(0, "item/commandExecution/requestApproval", json!({}))), 0, ok), name), Verdict::NotTriggered),
    ]
}

// ---- M17 --------------------------------------------------------------------------------

/// M17. Given: an approval of each kind (command, file, permissions) left unanswered through
/// one window of silence, and through a steer of its turn. Expected (the premise): nothing but
/// an answer ends it. 0.174.0: none ended within the window or through a steer (the steer is
/// answered with the running turn's id): unknown beyond the window.
fn m17_unanswered_approvals(case: &Case) {
    let kinds: Vec<(&str, &str, Box<dyn Fn(&Home) -> Value>, Config, Value)> = vec![
        ("command", "item/commandExecution/requestApproval", Box::new(|_| stream::escalated("call_c", "/bin/echo m17")), Config::default(), json!({})),
        ("file", "item/fileChange/requestApproval", Box::new(|_| stream::add_file("call_f", "m17.txt")), Config::default(), json!({"sandbox": "read-only"})),
        ("permissions", "item/permissions/requestApproval", Box::new(|h: &Home| stream::function("call_p", "request_permissions", json!({"reason": "Read it", "permissions": {"file_system": {"read": [h.work_str()]}}}))), Config { features: "request_permissions_tool = true", ..Default::default() }, json!({})),
    ];
    for (kind, want, call, cfg, extra) in kinds {
        let q = stream::Queue::new();
        let stream_ = Stream::start(case.rec.clone(), q.script());
        let home = Home::new(&case.rec, &stream_.base_url(), cfg.top, cfg.features, cfg.tables);
        q.call(call(&home));
        let mut c = start(case, &home, true, &[]);
        let t = thread_start(&mut c, thread_params(&home, "user", extra));
        let m = c.mark();
        let turn_id = turn(&mut c, &t, "go", "act-m17");
        let (_, req) = c.request(m, STEP).unwrap_or_else(|| point::broken(format!("no request; outline {:?}", outline(&c, m))));
        let silence = c.mark();
        std::thread::sleep(WINDOW);
        let steered = c.mark();
        let steer = c.call("turn/steer", json!({"threadId": t, "expectedTurnId": turn_id, "input": [{"type": "text", "text": "steer"}]}));
        if steer.as_ref().ok().map(|s| str_at(s, "/turnId")) != Some(turn_id.as_str()) {
            point::broken(format!("the steer was not taken: {steer:?}"));
        }
        std::thread::sleep(WINDOW);
        let answered_at = c.mark();
        c.call("turn/interrupt", json!({"threadId": t, "turnId": turn_id})).unwrap_or_else(|e| point::broken(format!("the interrupt: {e}")));
        c.turn_end(answered_at, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the interrupted turn did not end"));
        let frames = c.close();
        for p in judge_m17(kind, want, &frames, &req, &turn_id, [silence, steered, answered_at]) {
            case.point(p);
        }
    }
}

/// Nothing but an answer ends the request: within `[from, to)` no `resolved` of it and no end of
/// its turn (seen: NotFound); none seen is Unknown beyond the window.
fn judge_m17(kind: &str, want: &str, frames: &[Value], req: &Value, turn_id: &str, at: [usize; 3]) -> Vec<Point> {
    let f = Frames(frames);
    let within = |from: usize, to: usize| {
        let res = f.resolved(&req["id"]).into_iter().find(|i| (from..to).contains(i));
        let end = f.turn_end(turn_id).map(|e| e.0).filter(|i| (from..to).contains(i));
        match (res, end) {
            (None, None) => Seen::NotSeen("nothing ended it: unknown beyond the window".into()),
            other => Seen::No(format!("ended: resolved at {:?}, the turn's end at {:?}", other.0, other.1)),
        }
    };
    let trigger = Seen::is(Some(method(req) == want && str_at(req, "/params/turnId") == turn_id), format!("{} of turn {}", method(req), str_at(req, "/params/turnId")));
    vec![
        Point::new(format!("{kind}: through one window of silence")).trigger("the request of the turn", trigger.clone()).part("not ended", within(at[0], at[1])),
        Point::new(format!("{kind}: through a steer of its turn")).trigger("the request of the turn", trigger).part("not ended", within(at[1], at[2])),
    ]
}

fn counter_m17() -> Vec<Counter> {
    let mut out = Vec::new();
    for (kind, want) in [("command", "item/commandExecution/requestApproval"), ("file", "item/fileChange/requestApproval"), ("permissions", "item/permissions/requestApproval")] {
        let req = rq(0, want, json!({"turnId": "u1"}));
        let x = || nf("x", json!({}));
        let quiet = vec![req.clone(), x(), x(), x(), turn_done("u1", "interrupted")];
        let v = |f: Vec<Value>, n: &str| verdict_of(&judge_m17(kind, want, &f, &req, "u1", [1, 2, 4]), n);
        let n1 = format!("{kind}: through one window of silence");
        let n2 = format!("{kind}: through a steer of its turn");
        out.push(row("m17", &n1, "resolved in the silence", v(quiet.clone(), &n1), v(vec![req.clone(), resolved_of(0), x(), x(), turn_done("u1", "interrupted")], &n1), NotFound));
        out.push(row("m17", &n2, "the steer resolved it", v(quiet.clone(), &n2), v(vec![req.clone(), x(), resolved_of(0), x(), turn_done("u1", "interrupted")], &n2), NotFound));
        out.push(row("m17", &n2, "the steer ended the turn", v(quiet, &n2), v(vec![req.clone(), x(), turn_done("u1", "interrupted")], &n2), NotFound));
    }
    out
}

// ---- M18 --------------------------------------------------------------------------------

/// M18. Given: an answer `accept` and an interrupt written back to back, in both orders, eight
/// runs each. Expected: in every run one of them wins and the frames say which: the request
/// resolved once, before the turn's end, within the run's own frames, and either the answer won
/// (the item completed) or the interrupt did (the item declined or failed, the turn
/// interrupted). 0.174.0: in each of the 16 runs the interrupt won.
fn m18_answer_and_interrupt(case: &Case) {
    for answer_first in [true, false] {
        let q = stream::Queue::new();
        let mut r = run(case, q.script(), Config::default());
        let mut runs = Vec::new();
        for k in 0..8 {
            // The call alone: an interrupted turn asks the model for nothing more.
            q.push(stream::items("resp_m18", vec![stream::escalated(&format!("call_m18_{k}"), "/bin/echo m18")]));
            let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
            let m = r.codex.mark();
            let turn_id = turn(&mut r.codex, &t, "go", &format!("act-m18-{k}"));
            let (_, req) = r.codex.request(m, STEP).unwrap_or_else(|| point::broken("no request"));
            let interrupt = json!({"id": 9000 + k, "method": "turn/interrupt", "params": {"threadId": t, "turnId": turn_id}});
            let ans = json!({"id": req["id"], "result": {"decision": "accept"}});
            let (a, b) = if answer_first { (ans, interrupt) } else { (interrupt, ans) };
            r.codex.write(&a);
            r.codex.write(&b);
            r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
            std::thread::sleep(Duration::from_millis(500));
            runs.push((req, turn_id, m));
        }
        let frames = r.codex.close();
        // A request's id names one request of the run: a resolved is this run's by its id.
        let ids: Vec<&Value> = runs.iter().map(|r| &r.0["id"]).collect();
        for (k, id) in ids.iter().enumerate() {
            let asked = Frames(&frames).all(0, |x| x.get("method").is_some() && x.get("id") == Some(*id)).len();
            if asked != 1 || ids[..k].contains(id) {
                point::broken(format!("run {k}: the request id {id} names {asked} requests of the run"));
            }
        }
        for p in judge_m18(if answer_first { "the answer first" } else { "the interrupt first" }, &frames, &runs) {
            case.point(p);
        }
    }
}

/// Each run of M18 read in its own window: from its request's own frame (found from its turn's
/// start) to its turn's end; with no end seen, to the next run's start.
fn judge_m18(order: &str, frames: &[Value], runs: &[(Value, String, usize)]) -> Vec<Point> {
    let mut out = Vec::new();
    for (k, (req, turn_id, start)) in runs.iter().enumerate() {
        let next = runs.get(k + 1).map(|r| r.2).unwrap_or(frames.len());
        let all = Frames(&frames[..next]);
        let Some((from, _)) = all.find(*start, |x| x.get("id") == req.get("id") && method(x) == method(req)) else {
            point::broken(format!("run {k}: its request is not among its frames"));
        };
        let to = all.find(from, |x| method(x) == "turn/completed" && str_at(x, "/params/turn/id") == turn_id).map(|e| e.0 + 1).unwrap_or(next);
        let f = Frames(&frames[from..to]);
        let item_id = str_at(req, "/params/itemId");
        let a = point::answered(&f, &req["id"], None, turn_id, "interrupted");
        let ended = f.turn_end(turn_id).is_some();
        let answer_won = point::item_ended(&f, item_id, &["completed"], ended);
        let interrupt_won = match (&point::item_ended(&f, item_id, &["declined", "failed"], ended), &a.turn) {
            (Seen::Yes(w), Seen::Yes(_)) => Seen::Yes(w.clone()),
            (Seen::NotSeen(w), _) | (_, Seen::NotSeen(w)) => Seen::NotSeen(w.clone()),
            (i, t) => Seen::No(format!("{i:?}; {t:?}")),
        };
        let won = match (&answer_won, &interrupt_won) {
            (Seen::Yes(w), _) => Seen::Yes(format!("the answer: {w}")),
            (_, Seen::Yes(w)) => Seen::Yes(format!("the interrupt: {w}")),
            (Seen::NotSeen(w), _) | (_, Seen::NotSeen(w)) => Seen::NotSeen(w.clone()),
            _ => Seen::No(format!("neither: {answer_won:?}; {interrupt_won:?}")),
        };
        out.push(Point::new(format!("{order}, run {k}: one wins")).part("resolved before the end", a.resolved).part("resolved once", a.resolved_once).part("one wins", won));
        out.push(Point::new(format!("{order}, run {k}: the interrupt won")).part("the item declined or failed, the turn interrupted", interrupt_won));
    }
    out
}

fn counter_m18() -> Vec<Counter> {
    let mut out = Vec::new();
    for order in ["the answer first", "the interrupt first"] {
        // Eight runs as 0.174.0 sent them: each its request, its resolved, its item declined,
        // its turn interrupted.
        let one = |k: usize, resolved: usize, status: &str, turn: &str| {
            let mut v = vec![rq(k as u64, "item/commandExecution/requestApproval", json!({"itemId": format!("c{k}"), "turnId": format!("u{k}")}))];
            v.extend((0..resolved).map(|_| resolved_of(k as u64)));
            v.push(item_done(&format!("c{k}"), "commandExecution", status));
            v.push(turn_done(&format!("u{k}"), turn));
            v
        };
        // `early`: a resolved of the run's id arrives after its turn's start, before its
        // request (a late one of an earlier request).
        let built = |odd: Option<(usize, usize, &str, &str)>, early: Option<usize>| {
            let mut frames = Vec::new();
            let mut runs = Vec::new();
            for k in 0..8 {
                let (res, st, tu) = match odd {
                    Some((j, r, s, t)) if j == k => (r, s, t),
                    _ => (1, "declined", "interrupted"),
                };
                let f = one(k, res, st, tu);
                runs.push((f[0].clone(), format!("u{k}"), frames.len()));
                if early == Some(k) {
                    frames.push(resolved_of(k as u64));
                }
                frames.extend(f);
            }
            judge_m18(order, &frames, &runs)
        };
        let build = |odd| built(odd, None);
        let base = build(None);
        for k in 0..8 {
            let n1 = format!("{order}, run {k}: one wins");
            let n2 = format!("{order}, run {k}: the interrupt won");
            out.push(row("m18", &n1, "resolved twice in this run", verdict_of(&base, &n1), verdict_of(&build(Some((k, 2, "declined", "interrupted"))), &n1), NotFound));
            out.push(row("m18", &n1, "no resolved in this run", verdict_of(&base, &n1), verdict_of(&build(Some((k, 0, "declined", "interrupted"))), &n1), Unknown));
            out.push(row("m18", &n2, "the answer won this run", verdict_of(&base, &n2), verdict_of(&build(Some((k, 1, "completed", "interrupted"))), &n2), NotFound));
            out.push(row("m18", &n1, "its id resolved before its request, not after", verdict_of(&base, &n1), verdict_of(&built(Some((k, 0, "declined", "interrupted")), Some(k)), &n1), Unknown));
        }
    }
    out
}

// ---- M19 --------------------------------------------------------------------------------

/// M19. Given: a configuration that drops `WORKRIVER_*` and replaces the PATH; the five
/// variables set at a start and at a resume; the control with nothing set. Expected: the five
/// reach the tool; in the control the four are empty. 0.174.0: as expected, at a start and at a
/// resume, with Codex's own folder before the PATH given.
fn m19_tool_environment(case: &Case) {
    let tables = "[shell_environment_policy]\nexclude = [\"WORKRIVER_*\"]\nset = { PATH = \"/usr/bin:/bin\" }\n";
    let host = [("WORKRIVER_TOKEN", "host-value"), ("WORKRIVER_AGENT", "host/1/value"), ("WORKRIVER_HOME", "/nonexistent/host"), ("WORKRIVER_PORT", "1")];
    for set in [true, false] {
        let q = stream::Queue::new();
        let stream_ = Stream::start(case.rec.clone(), q.script());
        let home = Home::new(&case.rec, &stream_.base_url(), "", "", tables);
        let cfg = if set { json!({"config": {"shell_environment_policy.set": five(TOKEN)}}) } else { json!({}) };
        let mut c = start(case, &home, true, &host);
        let t = thread_start(&mut c, thread_params(&home, "user", cfg.clone()));
        for label in ["start", "resume"] {
            if label == "resume" {
                c.close();
                c = start(case, &home, true, &host);
                let mut p = thread_params(&home, "user", cfg.clone());
                p["threadId"] = json!(t);
                c.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
            }
            let call_id = format!("call_env_{label}");
            q.call(stream::command(&call_id, M19_PRINT));
            let m = c.mark();
            let turn_id = turn(&mut c, &t, "print", &format!("act-m19-{label}"));
            let (_, done) = item_completed(&c, m, &call_id, STEP).unwrap_or_else(|| point::broken("the command's item did not complete"));
            c.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
            case.point(judge_m19(set, label, &done));
        }
        c.close();
    }
}

pub const M19_PRINT: &str = "printf '%s\\n' \"WORKRIVER_TOKEN=$WORKRIVER_TOKEN\" \"WORKRIVER_AGENT=$WORKRIVER_AGENT\" \"WORKRIVER_HOME=$WORKRIVER_HOME\" \"WORKRIVER_PORT=$WORKRIVER_PORT\" \"PATH=$PATH\"";

/// The tool's printed variables (from its completed item) against the five, or, in the control,
/// the four empty. Codex puts a folder of its own before the PATH given.
fn judge_m19(set: bool, label: &str, done: &Value) -> Point {
    let out = done.pointer("/params/item/aggregatedOutput").and_then(Value::as_str);
    let line = |k: &str| out.and_then(|o| o.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string)));
    let want = five(TOKEN);
    let mut p = Point::new(if set { format!("the five set, at a {label}") } else { format!("control, nothing set, at a {label}: the four lost") })
        .part("the command exited 0", Seen::eq(done.pointer("/params/item/exitCode").and_then(Value::as_i64), 0));
    for k in ["WORKRIVER_TOKEN", "WORKRIVER_AGENT", "WORKRIVER_HOME", "WORKRIVER_PORT"] {
        let expected = if set { want[k].as_str().unwrap().to_string() } else { String::new() };
        p = p.part(k, Seen::eq(line(k), expected));
    }
    if set {
        let path = want["PATH"].as_str().unwrap();
        p = p.part("PATH ends with the one given", Seen::is(line("PATH").map(|l| l.ends_with(path)), format!("{:?}", line("PATH"))));
    }
    p
}

fn counter_m19() -> Vec<Counter> {
    let done = |out: &str, exit: i64| nf("item/completed", json!({"item": {"id": "c", "aggregatedOutput": out, "exitCode": exit}}));
    let control = "WORKRIVER_TOKEN=\nWORKRIVER_AGENT=\nWORKRIVER_HOME=\nWORKRIVER_PORT=\nPATH=/usr/bin:/bin\n";
    let set = format!("WORKRIVER_TOKEN={TOKEN}\nWORKRIVER_AGENT=measure/1/agent\nWORKRIVER_HOME=/nonexistent/workriver-home\nWORKRIVER_PORT=47999\nPATH=/x:/nonexistent/wr-bin:/usr/bin:/bin\n");
    let mut out = Vec::new();
    for label in ["start", "resume"] {
        let n1 = format!("control, nothing set, at a {label}: the four lost");
        let n2 = format!("the five set, at a {label}");
        out.push(row("m19", &n1, "the host's port leaks through", judge_m19(false, label, &done(control, 0)).verdict(), judge_m19(false, label, &done(&control.replace("PORT=\n", "PORT=1\n"), 0)).verdict(), NotFound));
        out.push(row("m19", &n1, "the command failed", judge_m19(false, label, &done(control, 0)).verdict(), judge_m19(false, label, &done(control, 1)).verdict(), NotFound));
        out.push(row("m19", &n2, "the home not set", judge_m19(true, label, &done(&set, 0)).verdict(), judge_m19(true, label, &done(&set.replace("HOME=/nonexistent/workriver-home", "HOME="), 0)).verdict(), NotFound));
    }
    out
}

// ---- M20, M21 ---------------------------------------------------------------------------

/// The assessment as the terminal builds it from the review's notification.
fn terminal_event(review: &Value, cwd: &str) -> Value {
    let rv = &review["review"];
    let mut e = json!({"id": review["reviewId"], "turn_id": review["turnId"], "started_at_ms": review["startedAtMs"], "completed_at_ms": review["completedAtMs"], "status": "denied", "decision_source": review["decisionSource"],
        "action": {"type": "command", "source": "unified_exec", "command": review["action"]["command"], "cwd": cwd}});
    for (k, n) in [("riskLevel", "risk_level"), ("userAuthorization", "user_authorization"), ("rationale", "rationale")] {
        if !rv[k].is_null() {
            e[n] = rv[k].clone();
        }
    }
    e
}

/// M20. Given: the scripted reviewer denies a command; the client builds the assessment as the
/// terminal does and calls `thread/approveGuardianDeniedAction`, then the same call again, then
/// with the notice's body unchanged, then for an unknown thread. Expected: the retry is
/// accepted and the model is told, once per call; the unchanged body and an unknown thread are
/// refused. 0.174.0: as expected (`{}` both times; one consent, then two; "unknown variant
/// `unifiedExec`"; an unknown thread refused).
fn m20_retry_action(case: &Case) {
    let q = stream::Queue::new();
    q.call(stream::escalated("call_den", "/bin/echo m20"));
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "auto_review", json!({})));
    let m = r.codex.mark();
    let first = turn(&mut r.codex, &t, "go", "act-m20");
    r.codex.turn_end(m, Some(&first), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    // The calls below act on the turn's review: without it their refusals would measure a
    // missing event, not the action. No review is a run that could not collect.
    let review = r.codex.frames()[m..].iter().find(|f| method(f) == "item/autoApprovalReview/completed" && str_at(f, "/params/turnId") == first).map(|f| f["params"].clone());
    let event = terminal_event(review.as_ref().unwrap_or_else(|| point::broken("no auto-approval review of the turn")), &r.home.work_str());
    let built = r.codex.call("thread/approveGuardianDeniedAction", json!({"threadId": t, "event": event}));
    let one = consents(&mut r, &t, "after one call");
    let again = r.codex.call("thread/approveGuardianDeniedAction", json!({"threadId": t, "event": event}));
    let two = consents(&mut r, &t, "after two calls");
    let unchanged = r.codex.call("thread/approveGuardianDeniedAction", json!({"threadId": t, "event": review.clone().unwrap_or(Value::Null)}));
    let unknown = r.codex.call("thread/approveGuardianDeniedAction", json!({"threadId": "00000000-0000-4000-8000-000000000000", "event": event}));
    r.codex.close();
    for p in judge_m20(review.as_ref(), &built, one, &again, two, &unchanged, &unknown) {
        case.point(p);
    }
}

/// A model turn; how many consents its input carries (the turn's request reaching the stream is
/// what the run collects).
fn consents(r: &mut Run, t: &str, label: &str) -> usize {
    let n = r.stream.calls().len();
    let m = r.codex.mark();
    let id = turn(&mut r.codex, t, "next", &format!("act-m20-{}", label.replace(' ', "-")));
    r.codex.turn_end(m, Some(&id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    let body = r.stream.calls().get(n).cloned().unwrap_or_else(|| point::broken("the turn's request did not reach the stream"));
    stream::Call { n, body }.texts("developer").iter().filter(|d| d.contains("Approved action")).count()
}

fn judge_m20(review: Option<&Value>, built: &Result<Value, Value>, one: usize, again: &Result<Value, Value>, two: usize, unchanged: &Result<Value, Value>, unknown: &Result<Value, Value>) -> Vec<Point> {
    let accepted = |r: &Result<Value, Value>| Seen::eq(Some(r.clone()), Ok(json!({})));
    let refused = |r: &Result<Value, Value>| Seen::is(Some(r.is_err()), format!("{r:?}"));
    vec![
        Point::new("the review denied").part("the review of the turn", Seen::eq(review.map(|r| str_at(r, "/review/status")), "denied")),
        Point::new("the assessment built as the terminal builds it").part("accepted", accepted(built)),
        Point::new("the model's next input, after one call: consents").part("one consent", Seen::eq(Some(one), 1)),
        Point::new("the same call a second time").part("accepted", accepted(again)),
        Point::new("the model's next input, after two calls: consents").part("two consents", Seen::eq(Some(two), 2)),
        Point::new("the notice's body sent unchanged").part("refused", refused(unchanged)),
        Point::new("an unknown thread").part("refused", refused(unknown)),
    ]
}

fn counter_m20() -> Vec<Counter> {
    let review = json!({"review": {"status": "denied"}});
    let ok: Result<Value, Value> = Ok(json!({}));
    let err: Result<Value, Value> = Err(json!({"message": "x"}));
    // (review, built, one, again, two, unchanged, unknown) as measured, and one changed per point.
    let v = |rv: &Value, built: &Result<Value, Value>, one: usize, again: &Result<Value, Value>, two: usize, unchanged: &Result<Value, Value>, unknown: &Result<Value, Value>, n: &str| verdict_of(&judge_m20(Some(rv), built, one, again, two, unchanged, unknown), n);
    let base = |n: &str| v(&review, &ok, 1, &ok, 2, &err, &err, n);
    let approved = json!({"review": {"status": "approved"}});
    let rows: [(&str, &str, Verdict); 7] = [
        ("the review denied", "the review approved", v(&approved, &ok, 1, &ok, 2, &err, &err, "the review denied")),
        ("the assessment built as the terminal builds it", "the call refused", v(&review, &err, 1, &ok, 2, &err, &err, "the assessment built as the terminal builds it")),
        ("the model's next input, after one call: consents", "the model not told", v(&review, &ok, 0, &ok, 2, &err, &err, "the model's next input, after one call: consents")),
        ("the same call a second time", "the second call refused", v(&review, &ok, 1, &err, 2, &err, &err, "the same call a second time")),
        ("the model's next input, after two calls: consents", "told once only", v(&review, &ok, 1, &ok, 1, &err, &err, "the model's next input, after two calls: consents")),
        ("the notice's body sent unchanged", "the unchanged body accepted", v(&review, &ok, 1, &ok, 2, &ok, &err, "the notice's body sent unchanged")),
        ("an unknown thread", "an unknown thread accepted", v(&review, &ok, 1, &ok, 2, &err, &ok, "an unknown thread")),
    ];
    rows.into_iter().map(|(n, o, changed)| row("m20", n, o, base(n), changed, NotFound)).collect()
}

/// M21. Given: a review that times out (its limit 1 s in the temporary configuration).
/// Expected: the command does not run. 0.174.0: the review times out, the command's item fails,
/// no request reaches the client, the turn completes.
fn m21_review_timeout(case: &Case) {
    let q = stream::Queue::new();
    q.call(stream::escalated("call_to", "/bin/echo m21"));
    let gate = stream::Gate::new();
    q.push_review(stream::held("resp_review_held", gate.clone(), vec![]));
    let mut r = run(case, q.script(), Config { tables: "[auto_review]\ntimeout_ms = 1000", ..Default::default() });
    let t = thread_start(&mut r.codex, thread_params(&r.home, "auto_review", json!({})));
    let m = r.codex.mark();
    let id = turn(&mut r.codex, &t, "go", "act-m21");
    let end = r.codex.turn_end(m, Some(&id), STEP);
    gate.release();
    if end.is_none() {
        point::broken("the turn did not end");
    }
    let frames = r.codex.close();
    case.point(judge_m21(&frames, m, &id));
}

fn judge_m21(frames: &[Value], from: usize, turn_id: &str) -> Point {
    let f = Frames(frames);
    let end = f.turn_end(turn_id);
    let review = f.find(from, |x| method(x) == "item/autoApprovalReview/completed" && str_at(x, "/params/turnId") == turn_id).map(|x| str_at(x.1, "/params/review/status"));
    let req = f.find(from, |x| x.get("id").is_some() && !method(x).is_empty()).map(|x| x.0).filter(|i| end.is_none_or(|e| *i < e.0));
    Point::new("timedOut, the command failed, no request")
        .part("the review timed out", Seen::eq(review, "timedOut"))
        .part("the command's item", point::item_ended(&f, "call_to", &["failed", "declined"], end.is_some()))
        .part("no request up to the turn's end", match (req, end) { (Some(i), _) => Seen::No(format!("a request at {i}")), (None, Some(_)) => Seen::Yes("none".into()), (None, None) => Seen::NotSeen("no end".into()) })
        .part("the turn", Seen::eq(end.map(|e| e.1), "completed"))
}

fn counter_m21() -> Vec<Counter> {
    let review = |s: &str| nf("item/autoApprovalReview/completed", json!({"turnId": "u1", "review": {"status": s}}));
    let base = vec![review("timedOut"), item_done("call_to", "commandExecution", "failed"), turn_done("u1", "completed")];
    let name = "timedOut, the command failed, no request";
    let v = |f: Vec<Value>| judge_m21(&f, 0, "u1").verdict();
    vec![
        row("m21", name, "the command ran", v(base.clone()), v(vec![review("timedOut"), item_done("call_to", "commandExecution", "completed"), turn_done("u1", "completed")]), NotFound),
        row("m21", name, "a request reached the client", v(base.clone()), v(vec![review("timedOut"), rq(0, "item/commandExecution/requestApproval", json!({})), item_done("call_to", "commandExecution", "failed"), turn_done("u1", "completed")]), NotFound),
        row("m21", name, "the review approved", v(base), v(vec![review("approved"), item_done("call_to", "commandExecution", "failed"), turn_done("u1", "completed")]), NotFound),
    ]
}

// ---- Automatic compaction (5.4) ----------------------------------------------------------

/// The limit Codex compacts at by itself, in the configuration.
const COMPACT_TOP: &str = "model_auto_compact_token_limit = 32768";

/// A script that says "done", its reply to request `n` with the limit's usage: Codex compacts in
/// the turn after it.
fn full_at(n: usize) -> Script {
    Box::new(move |c: &Call| {
        let input = if c.n == n { 32767 } else { 1 };
        stream::items_with_input(&format!("resp_{}", c.n), vec![stream::message(&format!("msg_{}", c.n), "done")], input)
    })
}

/// Given a limit of 32768 and that usage on the third reply, expect a compaction item
/// in the fourth turn, no legacy notification and a fifth turn on the same thread.
/// 0.179.0 did all three. Only the binary supplies the compaction frames.
fn compaction_at_the_automatic_limit(case: &Case) {
    let mut r = run(case, full_at(2), Config { top: COMPACT_TOP, ..Config::default() });
    let thread = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let mut prompt = |action: &str| {
        let from = r.codex.mark();
        let id = turn(&mut r.codex, &thread, "Next.", action);
        let (_, end) = r.codex.turn_end(from, Some(&id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        if end["params"]["turn"]["status"] != "completed" {
            point::broken(end);
        }
        id
    };
    for action in ["one", "two", "three"] {
        prompt(action);
    }
    let fourth = prompt("four");
    let fifth = prompt("five");
    case.point(judge_compaction(&r.codex.close(), &thread, &fourth, &fifth));
}

/// The two item frames must name the same item in the fourth turn of this thread.
fn judge_compaction(frames: &[Value], thread: &str, fourth: &str, fifth: &str) -> Point {
    let f = Frames(frames);
    let stage = |m: &str| f.find(0, |x| method(x) == m && str_at(x, "/params/item/type") == "contextCompaction"
        && str_at(x, "/params/threadId") == thread && str_at(x, "/params/turnId") == fourth);
    let start = stage("item/started");
    let end = stage("item/completed");
    let id = |(_, x)| str_at(x, "/params/item/id");
    let same_id = start.zip(end).map(|(a, b)| !id(a).is_empty() && id(a) == id(b));
    let done = f.turn_end(fourth);
    let next = f.turn_end(fifth);
    Point::new("automatic compaction in turn four, then another turn")
        .part("item/started before item/completed", Seen::before(start.map(|s| s.0), end.map(|e| e.0)))
        .part("same item id", Seen::eq(same_id, true))
        .part("item before turn end", Seen::before(end.map(|e| e.0), done.map(|d| d.0)))
        .part("no thread/compacted", Seen::eq(Some(f.find(0, |x| method(x) == "thread/compacted").is_none()), true))
        .part("fourth turn", Seen::eq(done.map(|d| d.1), "completed"))
        .part("fifth turn", Seen::eq(next.map(|n| n.1), "completed"))
        .part("in order", Seen::before(done.map(|d| d.0), next.map(|n| n.0)))
}

fn counter_compaction() -> Vec<Counter> {
    let item = |m| nf(m, json!({"threadId":"th", "turnId":"four", "item":{"type":"contextCompaction", "id":"cc"}}));
    let base = vec![item("item/started"), item("item/completed"), turn_done("four", "completed"), turn_done("five", "completed")];
    let judge = |frames: &[Value]| judge_compaction(frames, "th", "four", "five");
    let point = judge(&base);
    let change = |why: &str, edit: fn(&mut Vec<Value>), becomes| {
        let mut frames = base.clone();
        edit(&mut frames);
        row("compaction", &point.name, why, point.verdict(), judge(&frames).verdict(), becomes)
    };
    vec![
        change("reversed", |v| v.swap(0, 1), NotFound),
        change("another thread", |v| v[0]["params"]["threadId"] = json!("other"), Unknown),
        change("another turn", |v| v[1]["params"]["turnId"] = json!("other"), Unknown),
        change("another item", |v| v[1]["params"]["item"]["id"] = json!("other"), NotFound),
        change("also notified", |v| v.insert(2, nf("thread/compacted", json!({"threadId":"th", "turnId":"four"}))), NotFound),
        change("fourth failed", |v| v[2] = turn_done("four", "failed"), NotFound),
        change("fifth failed", |v| v[3] = turn_done("five", "failed"), NotFound),
        change("item after the turn's end", |v| v.swap(1, 2), NotFound),
        change("turns out of order", |v| v.swap(2, 3), NotFound),
    ]
}

// ---- M22 --------------------------------------------------------------------------------

/// What the user's message into the running turn says.
const INTO: &str = "MEASURED: blue";

/// The configuration that offers the model its sleep tool, `clock.sleep`.
const CLOCK: &str = "[features.current_time_reminder]\nenabled = true\nsleep_tool = true\n";

/// M22. Given: a `turn/start` into a running turn, at three points of it: in the middle of what
/// the model says (the turn asked the user without waiting before it), while the model sleeps
/// (`clock.sleep`), and while a command runs. Expected: the message is in the model's next
/// request and in none before; the sleep ends for it and the command does not; Codex echoes it
/// when it takes it into that request, so whatever the model says after the echo it says having
/// read it. 0.179.0: as expected, and Codex does not wait for the end of what the model was
/// saying: it drops the rest and asks again at once (its feature `instant_interrupt`, on unless
/// set otherwise).
fn m22_a_message_into_a_running_turn(case: &Case) {
    let into = |r: &mut Run, t: &str| {
        let b = r.codex.send("turn/start", turn_params(t, INTO, "act-m22-b"));
        let _ = r.codex.reply_to(b, STEP).unwrap_or_else(|| point::broken("no reply to the second turn/start"));
        b
    };
    // One message said, and half of another when the user's comes.
    let q = stream::Queue::new();
    q.push(stream::items("resp_ask", vec![stream::function("call_q", "request_user_input_async", json!({"questions": async_questions()}))]));
    let gate = stream::Gate::new();
    let mut half = vec![stream::created("resp_half")];
    half.extend(stream::item_steps(0, &stream::message("msg_1", "one said")));
    half.push(stream::Step::Event(json!({"type": "response.output_item.added", "output_index": 1, "item": stream::message("msg_2", "")})));
    half.push(stream::Step::Event(json!({"type": "response.output_text.delta", "output_index": 1, "item_id": "msg_2", "content_index": 0, "delta": "half of "})));
    half.push(stream::Step::Wait(gate.clone()));
    half.extend(stream::item_steps(1, &stream::message("msg_2", "half of another")));
    half.push(stream::completed("resp_half"));
    q.push(Reply::Sse(half));
    q.push(stream::items("resp_next", vec![stream::message("msg_3", "after it")]));
    let (mut r, t, a, m) = asked(case, &q, Config::default(), json!({}));
    if !gate.wait_held(STEP) {
        point::broken("the turn's second request did not reach the stream");
    }
    let running = r.stream.calls().len() - 1;
    r.codex.wait(m, STEP, |f| said_by(f, &["msg_2"])).unwrap_or_else(|| point::broken("the half message was not seen"));
    let b = into(&mut r, &t);
    // Long enough for what Codex does of itself while the answer is held.
    std::thread::sleep(Duration::from_secs(2));
    gate.release();
    r.codex.turn_end(m, Some(&a), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    std::thread::sleep(Duration::from_secs(1));
    let frames = r.codex.close();
    for p in judge_m22_answer(&frames, (b, &a, m), running, &r.stream.calls()) {
        case.point(p);
    }

    for (name, item, call) in [
        (M22_SLEEP, "sleep", json!({"type": "function_call", "id": "fc_wait", "call_id": "call_wait", "namespace": "clock", "name": "sleep", "arguments": json!({"duration_ms": 100_000}).to_string()})),
        (M22_COMMAND, "commandExecution", stream::command("call_wait", "sleep 4; echo ran-to-its-end")),
    ] {
        let q = stream::Queue::new();
        q.push(stream::items("resp_wait", vec![call]));
        q.push(stream::items("resp_next", vec![stream::message("msg_3", "after it")]));
        let (mut r, t, a, m) = asked(case, &q, Config { tables: CLOCK, ..Config::default() }, json!({}));
        let started = r.codex.wait(m, STEP, |f| method(f) == "item/started" && str_at(f, "/params/item/type") == item).is_some();
        let running = r.stream.calls().len() - 1;
        let t0 = Instant::now();
        let b = if started { into(&mut r, &t) } else { 0 };
        r.codex.turn_end(m, Some(&a), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        let took = t0.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        let frames = r.codex.close();
        case.point(judge_m22_wait(name, &frames, (b, &a, m), running, &r.stream.calls()).note(format!("the turn ended {} ms after the message", took.as_millis())));
    }
}

const M22_NEXT: &str = "a message while the model answers: the turn's next request has it, the running one not";
const M22_ECHO: &str = "its echo comes after all the running request said and before the next one says anything";
const M22_CUT: &str = "the rest of what the model was saying is dropped";
const M22_SLEEP: &str = "a message while the model sleeps: the sleep ends, the next request has both";
const M22_COMMAND: &str = "a message while a command runs: the command runs to its end, the next request has both";

/// A frame of what the model says in one of the messages `ids`.
fn said_by(f: &Value, ids: &[&str]) -> bool {
    method(f).starts_with("item/") && (ids.contains(&str_at(f, "/params/item/id")) || ids.contains(&str_at(f, "/params/itemId")))
}

/// Request `running` and those before it had not the message, the one after it has it.
fn read_next(p: Point, running: usize, calls: &[Value], ended: bool) -> Point {
    let has = |c: &Value| Call { n: 0, body: c.clone() }.texts("user").iter().any(|t| t == INTO);
    p.part("the requests up to then had it not", Seen::is(Some(!calls[..=running].iter().any(has)), format!("{} requests", running + 1)))
        .part("the next request has it", match calls.get(running + 1) {
            Some(c) => Seen::is(Some(has(c)), "the request's user messages"),
            None => Seen::is(ended.then_some(false), "no request after it"),
        })
}

/// The second `turn/start` joined turn `a`, which completed.
fn one_turn(p: Point, f: &Frames, (b, a, from): (u64, &str, usize)) -> Point {
    let named = f.reply(b).map(|(_, r)| r.ok().map(|r| str_at(r, "/turn/id")).unwrap_or(""));
    p.part("its reply names the running turn", Seen::eq(named, a))
        .part("one turn/started", Seen::eq(Some(f.all(from, |x| method(x) == "turn/started").len()), 1))
        .part("the turn", Seen::eq(f.turn_end(a).map(|e| e.1), "completed"))
}

fn judge_m22_answer(frames: &[Value], join: (u64, &str, usize), running: usize, calls: &[Value]) -> Vec<Point> {
    let f = Frames(frames);
    let echo = echo_in(&f, join.2, "act-m22-b");
    let before = f.all(join.2, |x| said_by(x, &["msg_1", "msg_2"])).last().map(|x| x.0);
    let next = f.find(join.2, |x| said_by(x, &["msg_3"])).map(|x| x.0);
    let whole = f.find(join.2, |x| said_by(x, &["msg_2"]) && str_at(x, "/params/item/text") == "half of another");
    let ended = f.turn_end(join.1).is_some();
    vec![
        read_next(one_turn(Point::new(M22_NEXT), &f, join), running, calls, ended),
        Point::new(M22_ECHO).part("after the running one", Seen::before(before, echo)).part("before the next one", Seen::before(echo, next)),
        Point::new(M22_CUT).part("the message half said is never whole", match whole {
            Some((i, _)) => Seen::No(format!("whole at {i}")),
            None => Seen::is(ended.then_some(true), "not whole up to the turn's end"),
        }),
    ]
}

fn judge_m22_wait(name: &str, frames: &[Value], join: (u64, &str, usize), running: usize, calls: &[Value]) -> Point {
    let f = Frames(frames);
    let sleep = name == M22_SLEEP;
    let item = if sleep { "sleep" } else { "commandExecution" };
    let at = |stage: &str| f.find(join.2, |x| method(x) == stage && str_at(x, "/params/item/type") == item).map(|x| x.0);
    let ended = f.turn_end(join.1).is_some();
    let trigger = match at("item/started") {
        Some(_) => Seen::Yes(String::new()),
        None => Seen::is(ended.then_some(false), "no such item"),
    };
    let out = calls.get(running + 1).map(|c| outputs_of(std::slice::from_ref(c), "call_wait").join("\n"));
    let word = if sleep { "Sleep interrupted by new input." } else { "ran-to-its-end" };
    read_next(one_turn(Point::new(name).trigger("the item", trigger), &f, join), running, calls, ended)
        .part("with the output", Seen::is(out.as_deref().map(|o| o.contains(word)), format!("{out:?}")))
        .part("its echo after the item's end", Seen::before(at("item/completed"), echo_in(&f, join.2, "act-m22-b")))
}

fn counter_m22() -> Vec<Counter> {
    let user = |t: &str| json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": t}]});
    let body = |its: Vec<Value>| json!({"input": its});
    let reply = json!({"id": 9, "result": {"turn": {"id": "u1"}}});
    let started = nf("turn/started", json!({"turn": {"id": "u1"}}));
    let echo = nf("item/started", json!({"item": {"id": "m9", "type": "userMessage", "clientId": "act-m22-b"}}));
    let said = |id: &str, t: &str| nf("item/completed", json!({"item": {"id": id, "type": "agentMessage", "text": t}}));
    let half = nf("item/agentMessage/delta", json!({"itemId": "msg_2", "delta": "half of "}));
    let after = said("msg_3", "after it");
    let done = turn_done("u1", "completed");
    let join = (9, "u1", 0);
    let first = body(vec![user("go")]);
    let with = body(vec![user("go"), user(INTO)]);
    let frames = vec![started.clone(), said("msg_1", "one said"), half.clone(), reply.clone(), echo.clone(), after.clone(), done.clone()];
    let early = vec![started.clone(), said("msg_1", "one said"), reply.clone(), echo.clone(), half.clone(), after.clone(), done.clone()];
    let late = vec![started.clone(), said("msg_1", "one said"), half.clone(), reply.clone(), after.clone(), echo.clone(), done.clone()];
    let whole = vec![started.clone(), said("msg_1", "one said"), half.clone(), reply.clone(), said("msg_2", "half of another"), echo.clone(), after.clone(), done.clone()];
    let v = |n: &str, f: &[Value], calls: &[Value]| verdict_of(&judge_m22_answer(f, join, 0, calls), n);
    let ok = [first.clone(), with.clone()];
    let mut out = vec![
        row("m22", M22_NEXT, "the running request had it", v(M22_NEXT, &frames, &ok), v(M22_NEXT, &frames, &[with.clone(), with.clone()]), NotFound),
        row("m22", M22_NEXT, "the next request has it not", v(M22_NEXT, &frames, &ok), v(M22_NEXT, &frames, &[first.clone(), first.clone()]), NotFound),
        row("m22", M22_NEXT, "no request after it", v(M22_NEXT, &frames, &ok), v(M22_NEXT, &frames, &[first.clone()]), NotFound),
        row("m22", M22_ECHO, "the echo at once", v(M22_ECHO, &frames, &ok), v(M22_ECHO, &early, &ok), NotFound),
        row("m22", M22_ECHO, "the echo after the next request's words", v(M22_ECHO, &frames, &ok), v(M22_ECHO, &late, &ok), NotFound),
        row("m22", M22_CUT, "the message said whole", v(M22_CUT, &frames, &ok), v(M22_CUT, &whole, &ok), NotFound),
    ];
    for (n, item, word) in [(M22_SLEEP, "sleep", "Wall time: 0.1 seconds\nSleep interrupted by new input."), (M22_COMMAND, "commandExecution", "ran-to-its-end")] {
        let it = |stage: &str| nf(stage, json!({"item": {"id": "call_wait", "type": item}}));
        let frames = vec![started.clone(), it("item/started"), reply.clone(), it("item/completed"), echo.clone(), after.clone(), done.clone()];
        let given = |o: &str, m: &str| body(vec![user("go"), json!({"type": "function_call_output", "call_id": "call_wait", "output": o}), user(m)]);
        let v = |f: &[Value], calls: &[Value]| judge_m22_wait(n, f, join, 0, calls).verdict();
        let ok = [first.clone(), given(word, INTO)];
        out.push(row("m22", n, "another output", v(&frames, &ok), v(&frames, &[first.clone(), given("Sleep completed.", INTO)]), NotFound));
        out.push(row("m22", n, "the next request has it not", v(&frames, &ok), v(&frames, &[first.clone(), given(word, "go on")]), NotFound));
        out.push(row("m22", n, "no such item", v(&frames, &ok), v(&[started.clone(), done.clone()], &ok), Verdict::NotTriggered));
    }
    out
}

// ---- M23 --------------------------------------------------------------------------------

/// The models M23's thread is started and resumed with; the configuration names a third.
const M23_FIRST: &str = "measured-model-one";
const M23_SECOND: &str = "measured-model-two";

/// M23. Given: a thread started with a model; a resume in a fresh app-server that names another;
/// a resume that names none. Expected: the reply and the next model request name the resume's
/// own. 0.179.0: as expected, and a resume that names none keeps the model the thread last ran,
/// not the configuration's.
fn m23_a_resume_with_another_model(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let mut thread = None;
    let mut seen = Vec::new();
    for (n, model) in [Some(M23_FIRST), Some(M23_SECOND), None].into_iter().enumerate() {
        if n > 0 {
            r.codex.close();
            r.codex = start(case, &r.home, true, &[]);
        }
        let mut p = thread_params(&r.home, "auto_review", model.map_or(json!({}), |m| json!({"model": m})));
        let method = if let Some(t) = &thread {
            p["threadId"] = json!(t);
            "thread/resume"
        } else {
            "thread/start"
        };
        let reply = r.codex.call(method, p).unwrap_or_else(|e| point::broken(e));
        let t = thread.get_or_insert_with(|| str_at(&reply, "/thread/id").to_string()).clone();
        let (before, m) = (r.stream.calls().len(), r.codex.mark());
        let tid = turn(&mut r.codex, &t, "go on", &format!("act-m23-{n}"));
        r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        let calls = r.stream.calls();
        let call = calls.get(before).unwrap_or_else(|| point::broken("the turn's request did not reach the stream"));
        seen.push((str_at(&reply, "/model").to_string(), str_at(call, "/model").to_string()));
    }
    r.codex.close();
    for p in judge_m23(&seen) {
        case.point(p);
    }
}

const M23_NAMES: [&str; 3] = ["a start's model is the one that runs", "a resume that names another model runs that one", "a resume that names none runs what the thread last ran"];

/// `seen`: of each start, the model its reply names and the one its turn's request names.
fn judge_m23(seen: &[(String, String)]) -> Vec<Point> {
    let one = |n: usize, model: &str| {
        Point::new(M23_NAMES[n])
            .part("the reply names it", Seen::eq(seen.get(n).map(|s| s.0.as_str()), model))
            .part("the model request names it", Seen::eq(seen.get(n).map(|s| s.1.as_str()), model))
    };
    vec![one(0, M23_FIRST), one(1, M23_SECOND), one(2, M23_SECOND)]
}

fn counter_m23() -> Vec<Counter> {
    let of = |models: [&str; 3]| judge_m23(&models.map(|m| (m.to_string(), m.to_string())));
    let base = || of([M23_FIRST, M23_SECOND, M23_SECOND]);
    let v = |n: usize, otherwise: &'static str, changed: [&str; 3]| row("m23", M23_NAMES[n], otherwise, verdict_of(&base(), M23_NAMES[n]), verdict_of(&of(changed), M23_NAMES[n]), NotFound);
    vec![
        v(0, "the configuration's model runs", ["configured", M23_SECOND, M23_SECOND]),
        v(1, "the thread goes on with its first model", [M23_FIRST, M23_FIRST, M23_FIRST]),
        v(2, "the configuration's model runs", [M23_FIRST, M23_SECOND, "configured"]),
    ]
}

// ---- M24 --------------------------------------------------------------------------------

/// M24. Given, of two threads: a start with developer instructions, a turn and the close; a
/// resume in a fresh app-server, of the first with other developer instructions, of the second
/// (the control) with none; then three turns, the second of which Codex compacts in by itself.
/// Read in the developer messages, as M10. 0.179.0: until the compaction the model is given the
/// start's; after it the resume's, and in the control none, which is why the adapter gives the
/// guide at a resume too. Should Codex change: the first point fails when a resume's are given
/// at once (5.1's guide before the next prompt is then not needed), the second when a resumed
/// agent loses its guide at a compaction though it is given one, the last when Codex keeps the
/// start's by itself.
fn m24_the_guide_after_a_resume_and_a_compaction(case: &Case) {
    let runs = [json!({"developerInstructions": M10_GUIDE_RESUME}), json!({})].map(|given| {
        let mut r = run(case, full_at(1), Config { top: COMPACT_TOP, ..Config::default() });
        let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({"developerInstructions": M10_GUIDE_START})));
        let one = |r: &mut Run, action: &str| {
            let (before, m) = (r.stream.calls().len(), r.codex.mark());
            let tid = turn(&mut r.codex, &t, "go on", action);
            r.codex.turn_end(m, Some(&tid), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
            let compacted = r.codex.frames()[m..].iter().any(|f| method(f) == "item/completed" && str_at(f, "/params/item/type") == "contextCompaction" && str_at(f, "/params/turnId") == tid);
            let held = r.stream.calls().into_iter().enumerate().skip(before).map(|(n, body)| {
                let dev = Call { n, body }.texts("developer");
                [M10_GUIDE_START, M10_GUIDE_RESUME].into_iter().filter(|g| dev.iter().any(|d| d.contains(g))).collect()
            });
            (compacted, held.collect())
        };
        let _: (bool, Vec<Vec<&str>>) = one(&mut r, "act-m24-1");
        r.codex.close();
        r.codex = start(case, &r.home, true, &[]);
        let mut p = thread_params(&r.home, "user", given);
        p["threadId"] = json!(t);
        r.codex.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
        let turns = ["act-m24-2", "act-m24-3", "act-m24-4"].map(|a| one(&mut r, a));
        r.codex.close();
        turns
    });
    for p in judge_m24(&runs) {
        case.point(p);
    }
}

const M24_NAMES: [&str; 4] = [
    "a resume with other developer instructions: until the compaction every request has the start's alone",
    "a resume with other developer instructions: after the compaction every request has the resume's alone",
    "a resume without developer instructions: until the compaction every request has the start's alone",
    "a resume without developer instructions: after the compaction no request has any",
];

/// Of each resume, its three turns: whether a compaction's item completed in it, and the
/// developer instructions each request has.
type M24Seen = [[(bool, Vec<Vec<&'static str>>); 3]; 2];

/// In the turn of the compaction the last request is the turn's own, sent after it; the one
/// before asks for the summary.
fn judge_m24(runs: &M24Seen) -> Vec<Point> {
    let mut out = Vec::new();
    for (k, ([two, three, four], after)) in runs.iter().zip([vec![M10_GUIDE_RESUME], vec![]]).enumerate() {
        let (summary, own) = three.1.split_at(three.1.len().saturating_sub(1));
        for (name, first, second, want) in [(M24_NAMES[2 * k], &two.1[..], summary, vec![M10_GUIDE_START]), (M24_NAMES[2 * k + 1], own, &four.1[..], after)] {
            let all = |held: &[Vec<&str>]| Seen::is(Some(!held.is_empty() && held.iter().all(|h| *h == want)), format!("{held:?}"));
            out.push(
                Point::new(name)
                    .trigger("a compaction in the second turn alone", Seen::is(Some((two.0, three.0, four.0) == (false, true, false)), ""))
                    .part("the requests of the earlier turn", all(first))
                    .part("the requests of the later one", all(second)),
            );
        }
    }
    out
}

fn counter_m24() -> Vec<Counter> {
    let base = || -> M24Seen {
        [vec![M10_GUIDE_RESUME], vec![]].map(|after| {
            let first = || vec![M10_GUIDE_START];
            [(false, vec![first()]), (true, vec![first(), after.clone()]), (false, vec![after])]
        })
    };
    let v = |n: usize, otherwise: &str, becomes: Verdict, change: fn(&mut M24Seen)| {
        let mut b = base();
        change(&mut b);
        row("m24", M24_NAMES[n], otherwise, verdict_of(&judge_m24(&base()), M24_NAMES[n]), verdict_of(&judge_m24(&b), M24_NAMES[n]), becomes)
    };
    vec![
        v(0, "the resume's given at once", NotFound, |b| b[0][0].1[0] = vec![M10_GUIDE_RESUME]),
        v(0, "none in the request for the summary", NotFound, |b| b[0][1].1[0] = vec![]),
        v(0, "no compaction", Verdict::NotTriggered, |b| b[0][1].0 = false),
        v(1, "none in the compaction's turn", NotFound, |b| b[0][1].1[1] = vec![]),
        v(1, "none in the next turn", NotFound, |b| b[0][2].1[0] = vec![]),
        v(1, "the start's kept", NotFound, |b| b[0][2].1[0] = vec![M10_GUIDE_START]),
        v(1, "no request in the next turn", NotFound, |b| b[0][2].1.clear()),
        v(2, "none from the resume on", NotFound, |b| b[1][0].1[0] = vec![]),
        v(3, "the start's kept", NotFound, |b| b[1][1].1[1] = vec![M10_GUIDE_START]),
        v(3, "no compaction", Verdict::NotTriggered, |b| b[1][1].0 = false),
    ]
}

// ---- M25 --------------------------------------------------------------------------------

/// M25. Given: a command that runs longer than the model waits for it, in a turn that then ends,
/// and in one the user interrupts. Expected: what the line of an idle agent stands on (sidecar.md
/// 5.2): the command's item starts in our thread with one action that gives its words, is still
/// open at the turn's end, and completes, by the same id, when the command ends. 0.179.0: as
/// expected, and an interrupt does not end the command.
fn m25_a_command_past_its_turn(case: &Case) {
    for stop in [false, true] {
        let q = stream::Queue::new();
        q.push(stream::items("resp_bg", vec![stream::function("call_bg", "exec_command", json!({"cmd": M25_COMMAND, "login": false, "yield_time_ms": 250}))]));
        let gate = stream::Gate::new();
        let last = vec![stream::message("msg_bg", "it runs on")];
        q.push(if stop { stream::held("resp_last", gate.clone(), last) } else { stream::items("resp_last", last) });
        let (mut r, t, id, m) = asked(case, &q, Config::default(), json!({}));
        if stop {
            if !gate.wait_held(STEP) {
                point::broken("the turn's second request did not reach the stream");
            }
            r.codex.call("turn/interrupt", json!({"threadId": t, "turnId": id})).unwrap_or_else(|e| point::broken(e));
        }
        r.codex.turn_end(m, Some(&id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        item_completed(&r.codex, m, "call_bg", STEP);
        gate.release();
        case.point(judge_m25(stop, &r.codex.close(), &t, &id));
    }
}

const M25_COMMAND: &str = "sleep 4; echo m25";

fn judge_m25(stop: bool, frames: &[Value], thread: &str, turn_id: &str) -> Point {
    let f = Frames(frames);
    let stage = |m: &str| f.find(0, |x| method(x) == m && str_at(x, "/params/item/type") == "commandExecution" && str_at(x, "/params/item/id") == "call_bg");
    let (start, end, done) = (stage("item/started"), stage("item/completed"), f.turn_end(turn_id));
    let (how, status) = if stop { ("a turn interrupted", "interrupted") } else { ("a turn that ends", "completed") };
    let words = start.map(|(_, x)| x.pointer("/params/item/commandActions").and_then(Value::as_array).map(|a| a.iter().map(|a| str_at(a, "/command").to_owned()).collect::<Vec<_>>()));
    Point::new(format!("{how}: its command's item completes later, by the same id and thread"))
        .part("the turn", Seen::eq(done.map(|d| d.1), status))
        .part("the item's one action", Seen::eq(words, Some(vec![M25_COMMAND.to_owned()])))
        .part("its thread at the start", Seen::eq(start.map(|(_, x)| str_at(x, "/params/threadId")), thread))
        .part("its thread at the end", Seen::eq(end.map(|(_, x)| str_at(x, "/params/threadId")), thread))
        .part("started before the turn's end", Seen::before(start.map(|s| s.0), done.map(|d| d.0)))
        .part("completed after the turn's end", Seen::before(done.map(|d| d.0), end.map(|e| e.0)))
}

fn counter_m25() -> Vec<Counter> {
    let item = |m: &str| nf(m, json!({"threadId": "th", "turnId": "u1", "item": {"type": "commandExecution", "id": "call_bg", "commandActions": [{"type": "unknown", "command": M25_COMMAND}]}}));
    let mut rows = Vec::new();
    for (stop, status) in [(false, "completed"), (true, "interrupted")] {
        let base = vec![item("item/started"), turn_done("u1", status), item("item/completed")];
        let judge = |frames: &[Value]| judge_m25(stop, frames, "th", "u1");
        let point = judge(&base);
        let mut change = |why: &str, edit: fn(&mut Vec<Value>), becomes| {
            let mut frames = base.clone();
            edit(&mut frames);
            rows.push(row("m25", &point.name, why, point.verdict(), judge(&frames).verdict(), becomes));
        };
        change("the command ends with its turn", |v| v.swap(1, 2), NotFound);
        change("the item never completes", |v| drop(v.pop()), Unknown);
        change("it completes under another id", |v| v[2]["params"]["item"]["id"] = json!("other"), Unknown);
        change("it completes in another thread", |v| v[2]["params"]["threadId"] = json!("other"), NotFound);
        change("another thread's item", |v| v[0]["params"]["threadId"] = json!("other"), NotFound);
        change("two actions", |v| v[0]["params"]["item"]["commandActions"] = json!([{"command": "sleep 4"}, {"command": "echo m25"}]), NotFound);
        change("no actions", |v| v[0]["params"]["item"]["commandActions"] = Value::Null, NotFound);
        change("the turn failed", |v| v[1] = turn_done("u1", "failed"), NotFound);
    }
    rows
}

// ---- M26 --------------------------------------------------------------------------------

/// The message that has the model open a sub-agent. Only our own thread's requests to the model
/// hold it: the sub-agent is opened without our thread's history.
const M26_ASKED: &str = "MEASURED-M26: open a helper";

/// M26. Given: the model opens a sub-agent (`collaboration/spawn_agent`), the product's adapter and
/// core reading the frames. The sub-agent ends first, a second message waiting; the user stops,
/// beside the sub-agent's turn and after it; the agent ends first, and the sub-agent then asks for
/// an approval, is answered and ends, the second message 2 s later. And a command sent to the
/// automatic review, with no sub-agent. Expected (sidecar.md 5.2): a sub-agent's frames come on our
/// connection under its own thread, and no turn of ours starts or ends by them. 0.179.0: as
/// expected. A stop of our turn leaves the sub-agent's running, the sub-agent's end starts no turn
/// of ours, and the review sends nothing of a thread of its own.
fn m26_a_sub_agent_beside_our_turn(case: &Case) {
    let said = || vec![stream::message("msg_sub", "said")];
    let over = |p: &mut Product, sub: &stream::Gate| {
        sub.release();
        p.needs("the sub-agent's end", |g| m26(g).is_some_and(|i| i.its_end.is_some()));
    };
    let spans = |p: &mut Product, n: usize| p.needs(&format!("{n} spans ended"), |g| m26_hows(g).len() == n);

    let g = m26_run(case, said(), |p, ours, sub| {
        over(p, sub);
        p.give(prompt("act-b", 2, "next"));
        ours.release();
        spans(p, 2);
    });
    case.point(judge_m26_frames(&g));
    case.point(judge_m26_first(&g));

    for after in [false, true] {
        let g = m26_run(case, said(), |p, ours, sub| {
            if after {
                over(p, sub);
            }
            if !ours.wait_held(STEP) {
                point::broken("our turn's second request did not reach the stream");
            }
            p.give(workriver_sidecar::testing::stop("stop-m26", 1, 1));
            spans(p, 1);
            over(p, sub);
        });
        case.point(judge_m26_stop(after, &g));
    }

    let g = m26_run(case, vec![stream::escalated("call_sub", "/bin/echo m26")], |p, ours, sub| {
        ours.release();
        spans(p, 1);
        sub.release();
        p.needs("the sub-agent's request", |g| g.rows.iter().any(|r| r.kind == "request"));
        let request = p.got.rows.iter().find(|r| r.kind == "request").and_then(|r| r.body["request"].as_u64());
        p.give(workriver_sidecar::testing::answer("ans-m26", 1, request.unwrap_or_else(|| point::broken("a request row with no id")), "accept"));
        over(p, sub);
        // Long enough for what Codex does of itself at that end.
        p.until(Duration::from_secs(2), |_| false);
        p.give(prompt("act-b", 2, "next"));
        // Our first turn, the request outside it, and the second message's turn.
        spans(p, 3);
    });
    case.point(judge_m26_last(&g));
    case.point(judge_m26_asks(&g));
    case.point(judge_m26_no_turn(&g));

    let (_s, home) = product::run_stream(case, once(vec![stream::escalated("call_rev", "/bin/echo m26")]), "", "", "");
    let mut p = Product::start(case, &home, rig::launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    product::prompted(&mut p, "act-a", "go");
    case.point(judge_m26_review(&p.close()));
}

/// The model opens a sub-agent; our turn's next request waits at the first gate and the
/// sub-agent's first, which is answered `its`, at the second. The approvals go to the user.
fn m26_run(case: &Case, its: Vec<Value>, act: impl FnOnce(&mut Product, &stream::Gate, &stream::Gate)) -> Got {
    let (ours, sub) = (stream::Queue::new(), stream::Queue::new());
    let (go_ours, go_sub) = (stream::Gate::new(), stream::Gate::new());
    let args = json!({"task_name": "helper", "message": "help", "fork_turns": "none"});
    ours.push(stream::items("resp_open", vec![json!({"type": "function_call", "id": "fc_open", "call_id": "call_open", "namespace": "collaboration", "name": "spawn_agent", "arguments": args.to_string()})]));
    ours.push(stream::held("resp_ours", go_ours.clone(), vec![stream::message("msg_ours", "ours")]));
    sub.push(stream::held("resp_sub", go_sub.clone(), its));
    let (mut to_ours, mut to_sub) = (ours.script(), sub.script());
    let script: Script = Box::new(move |c: &Call| if c.texts("user").iter().any(|t| t == M26_ASKED) { to_ours(c) } else { to_sub(c) });
    let (_s, home) = product::run_stream(case, script, "", "", "");
    let user: rig::Rewrite = Some(Box::new(|v: &mut Value| {
        if v["method"] == "thread/start" {
            v["params"]["approvalsReviewer"] = json!("user");
        }
    }));
    let mut p = Product::start_with(case, &home, rig::launch(case, &home, 1, None, None), &home.root.join("output.sqlite"), user);
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    p.give(prompt("act-a", 1, M26_ASKED));
    p.needs("the sub-agent's turn", |g| m26(g).is_some());
    act(&mut p, &go_ours, &go_sub);
    go_ours.release();
    go_sub.release();
    p.close()
}

/// Our thread and its first turn, the sub-agent's (the thread our own item names), and where each
/// turn ended.
struct M26<'a> {
    ours: &'a str,
    turn: &'a str,
    sub: &'a str,
    its: &'a str,
    end: Option<usize>,
    its_end: Option<usize>,
}

fn m26(g: &Got) -> Option<M26<'_>> {
    let f = Frames(&g.frames);
    let given = |m: &str, at: &str| product::first_reply_to(g, m).and_then(|(_, r)| r.ok()).map(|r| str_at(r, at));
    let (ours, turn) = (given("thread/start", "/thread/id")?, given("turn/start", "/turn/id")?);
    let sub = str_at(f.find(0, |x| str_at(x, "/params/item/type") == "subAgentActivity")?.1, "/params/item/agentThreadId");
    let its = str_at(f.find(0, |x| method(x) == "turn/started" && str_at(x, "/params/threadId") == sub)?.1, "/params/turn/id");
    let end = |t: &str| f.turn_end(t).map(|e| e.0);
    Some(M26 { ours, turn, sub, its, end: end(turn), its_end: end(its) })
}

/// How each span of the product ended, in order.
fn m26_hows(g: &Got) -> Vec<TurnHow> {
    g.sent.iter().filter_map(|f| if let ToDaemon::TurnEnded { how, .. } = f { Some(*how) } else { None }).collect()
}

/// The binary's line at which the product first said `want`, after it had said `before`.
fn m26_said(g: &Got, before: Live, want: Live) -> Option<usize> {
    let mut states = g.sent.iter().zip(&g.sent_at).filter_map(|(f, at)| if let ToDaemon::State { state, .. } = f { Some((*state, at - 1)) } else { None });
    states.find(|s| s.0 == before)?;
    states.find(|s| s.0 == want).map(|s| s.1)
}

const M26_FRAMES: &str = "a sub-agent's frames come on our connection, each under its own thread and turn";
const M26_FIRST: &str = "the sub-agent ends first: the agent works on, and a message that waits is written at its own end";
const M26_STOP: [&str; 2] = ["a stop beside the sub-agent's turn: our own turn ends, the sub-agent's runs on", "a stop after the sub-agent's end: our own turn ends"];
const M26_LAST: &str = "the agent ends first: idle at its own end, the sub-agent's turn running on";
const M26_ASKS: &str = "an approval inside a sub-agent: a card, under its thread and turn, and Codex takes the answer";
const M26_NO_TURN: &str = "a sub-agent that ends while the agent is idle starts no turn of ours";
const M26_REVIEW: &str = "the automatic review sends nothing of a thread of its own";

/// The point `name`, of a run in which a sub-agent's turn started.
fn m26_point(name: &str, g: &Got, parts: impl FnOnce(Point, &M26) -> Point) -> Point {
    let p = Point::new(name);
    match m26(g) {
        Some(i) => parts(p.trigger("a sub-agent's turn", Seen::Yes(String::new())), &i),
        None => p.trigger("a sub-agent's turn", Seen::NotSeen("none".into())),
    }
}

fn judge_m26_frames(g: &Got) -> Point {
    let of = |turn: &str| g.frames.iter().filter(|f| turn == str_at(f, "/params/turnId") || turn == str_at(f, "/params/turn/id")).collect::<Vec<_>>();
    let others = |turn: &str, thread: &str| of(turn).into_iter().filter(|f| str_at(f, "/params/threadId") != thread).map(method).collect::<Vec<_>>();
    m26_point(M26_FRAMES, g, |p, i| {
        let kinds: Vec<&str> = of(i.its).into_iter().map(method).collect();
        let missing: Vec<&str> = ["turn/started", "item/started", "item/completed", "thread/tokenUsage/updated", "turn/completed"].into_iter().filter(|m| !kinds.contains(m)).collect();
        p.part("its thread is not ours", Seen::is(Some(i.sub != i.ours), ""))
            .part("its turn's frames not under its thread", Seen::eq(Some(others(i.its, i.sub)), vec![]))
            .part("our turn's not under ours", Seen::eq(Some(others(i.turn, i.ours)), vec![]))
            .part("of its turn's kinds of frame, missing", Seen::eq(Some(missing), vec![]))
    })
}

fn judge_m26_first(g: &Got) -> Point {
    let written = g.written.iter().zip(&g.at).find(|(w, _)| str_at(w, "/params/clientUserMessageId") == "act-b").map(|(_, at)| *at);
    m26_point(M26_FIRST, g, |p, i| {
        p.part("the sub-agent's end before ours", Seen::before(i.its_end, i.end))
            .part("idle at our own", Seen::eq(m26_said(g, Live::Working, Live::Idle).map(Some), i.end))
            .part("the message written after it", Seen::before(i.end, written))
    })
}

fn judge_m26_stop(after: bool, g: &Got) -> Point {
    let interrupts: Vec<Value> = g.written.iter().filter(|w| method(w) == "turn/interrupt").map(|w| w["params"].clone()).collect();
    let status = |t: &str| Frames(&g.frames).turn_end(t).map(|e| e.1);
    m26_point(M26_STOP[usize::from(after)], g, |p, i| {
        p.part("what was interrupted", Seen::eq(Some(interrupts), vec![json!({"threadId": i.ours, "turnId": i.turn})]))
            .part("our turn", Seen::eq(status(i.turn), "interrupted"))
            .part("as the product says it", Seen::eq(m26_hows(g).first().copied(), TurnHow::Interrupted))
            .part("the sub-agent's turn", Seen::eq(status(i.its), "completed"))
            .part("one end before the other", if after { Seen::before(i.its_end, i.end) } else { Seen::before(i.end, i.its_end) })
    })
}

fn judge_m26_last(g: &Got) -> Point {
    m26_point(M26_LAST, g, |p, i| {
        p.part("our end before the sub-agent's", Seen::before(i.end, i.its_end))
            .part("idle at our own", Seen::eq(m26_said(g, Live::Working, Live::Idle).map(Some), i.end))
    })
}

fn judge_m26_asks(g: &Got) -> Point {
    let f = Frames(&g.frames);
    let Some((at, req)) = f.request(0, "item/commandExecution/requestApproval") else {
        return Point::new(M26_ASKS).trigger("the request", Seen::NotSeen("none".into()));
    };
    m26_point(M26_ASKS, g, |_, i| {
        point::answered(&f, &req["id"], Some(("call_sub", &["completed"])), i.its, "completed")
            .point(M26_ASKS)
            .part("its thread", Seen::eq(Some(str_at(req, "/params/threadId")), i.sub))
            .part("its turn", Seen::eq(Some(str_at(req, "/params/turnId")), i.its))
            .part("blocked at it", Seen::eq(m26_said(g, Live::Idle, Live::Blocked), at))
            .part("idle again before the sub-agent's end", Seen::before(m26_said(g, Live::Blocked, Live::Idle), i.its_end))
    })
}

fn judge_m26_no_turn(g: &Got) -> Point {
    let last = product::reply_to(g, "turn/start").and_then(|(_, r)| r.ok()).map(|r| str_at(r, "/turn/id")).unwrap_or_default();
    m26_point(M26_NO_TURN, g, |p, i| {
        let next = i.its_end.and_then(|e| Frames(&g.frames).find(e, |f| method(f) == "turn/started" && str_at(f, "/params/threadId") == i.ours));
        p.part("our next turn is the second message's", Seen::eq(next.map(|(_, f)| str_at(f, "/params/turn/id")), last))
            .part("another than the first", Seen::is(Some(last != i.turn), last))
    })
}

fn judge_m26_review(g: &Got) -> Point {
    let reviewed = g.frames.iter().any(|f| method(f) == "item/autoApprovalReview/completed");
    let ours = product::first_reply_to(g, "thread/start").and_then(|(_, r)| r.ok()).map(|r| str_at(r, "/thread/id")).unwrap_or_default();
    let others: Vec<&str> = g.frames.iter().filter(|f| ["/params/threadId", "/params/thread/id"].iter().any(|p| !["", ours].contains(&str_at(f, p)))).map(method).collect();
    Point::new(M26_REVIEW)
        .trigger("a review", if reviewed { Seen::Yes(String::new()) } else { Seen::NotSeen("none".into()) })
        .part("frames of another thread", Seen::eq(Some(others), vec![]))
        .part("turns started", Seen::eq(Some(g.frames.iter().filter(|f| method(f) == "turn/started").count()), 1))
}

fn counter_m26() -> Vec<Counter> {
    let of = |m: &str, (th, t): (&str, &str), item: Value| nf(m, json!({"threadId": th, "turnId": t, "item": item}));
    let turn = |m: &str, (th, t): (&str, &str), status: &str| nf(m, json!({"threadId": th, "turn": {"id": t, "status": status}}));
    let (ours, its, next) = (("th", "u1"), ("sub", "s1"), ("th", "u2"));
    let began = |t| turn("turn/started", t, "inProgress");
    let ended = |t| turn("turn/completed", t, "completed");
    let reply = |id: u64, r: Value| json!({"id": id, "result": r});
    let call = |id: u64, m: &str, params: Value| json!({"id": id, "method": m, "params": params});
    let calls = || vec![call(1, "thread/start", json!({})), call(2, "turn/start", json!({"clientUserMessageId": "act-a"}))];
    let open = of("item/started", ours, json!({"type": "subAgentActivity", "id": "call_open", "agentThreadId": "sub"}));
    let head = || vec![reply(1, json!({"thread": {"id": "th"}})), reply(2, json!({"turn": {"id": "u1"}})), began(ours), open.clone(), began(its)];
    let msg = json!({"type": "agentMessage", "id": "msg_sub"});
    let said = || vec![of("item/started", its, msg.clone()), of("item/completed", its, msg.clone()), nf("thread/tokenUsage/updated", json!({"threadId": "sub", "turnId": "s1"})), ended(its)];
    // The frames, the product's writes after the first two, and what it said, each at its line.
    let got = |rest: Vec<Value>, writes: Vec<(Value, usize)>, says: Vec<(ToDaemon, usize)>| {
        let (more, at): (Vec<Value>, Vec<usize>) = writes.into_iter().unzip();
        let (sent, sent_at): (Vec<ToDaemon>, Vec<usize>) = says.into_iter().map(|(f, at)| (f, at + 1)).unzip();
        let mut g = product::made([head(), rest].concat(), [calls(), more].concat(), Vec::new(), sent, false);
        g.at = [vec![0, 1], at].concat();
        g.sent_at = sent_at;
        g
    };
    let state = |s: Live| ToDaemon::State { seq: 1, state: s, turn: 1, session: None, runs_model: None, runs_version: None };
    let (idle, working, blocked) = (state(Live::Idle), state(Live::Working), state(Live::Blocked));
    let over = |how: TurnHow| ToDaemon::TurnEnded { seq: 1, turn: 1, how, why: None };
    let second = |id: u64| call(id, "turn/start", json!({"clientUserMessageId": "act-b"}));

    // Lines 5 to 8 the sub-agent's, 9 our end.
    let first = got([said(), vec![ended(ours)]].concat(), vec![(second(3), 10)], vec![(idle.clone(), 0), (working.clone(), 1), (idle.clone(), 9)]);
    // Line 5 our end, or 9 after the sub-agent's.
    let interrupt = |t: &str| call(3, "turn/interrupt", json!({"threadId": "th", "turnId": t}));
    let stopped = |after: bool| {
        let end = vec![turn("turn/completed", ours, "interrupted")];
        let rest = if after { [said(), end].concat() } else { [end, said()].concat() };
        got(rest, vec![(interrupt("u1"), 5)], vec![(over(TurnHow::Interrupted), 5)])
    };
    // Line 5 our end, 6 the request, 7 its end, 8 the command's, 9 the sub-agent's end, 11 our next turn.
    let ask = json!({"id": 0, "method": "item/commandExecution/requestApproval", "params": {"threadId": "sub", "turnId": "s1", "itemId": "call_sub"}});
    let ran = of("item/completed", its, json!({"type": "commandExecution", "id": "call_sub", "status": "completed"}));
    let last = got(
        vec![ended(ours), ask, resolved_of(0), ran, ended(its), reply(3, json!({"turn": {"id": "u2"}})), began(next)],
        vec![(second(3), 10)],
        vec![(idle.clone(), 0), (working.clone(), 1), (idle.clone(), 5), (blocked.clone(), 6), (idle.clone(), 6)],
    );
    let review = {
        let mut g = product::made(vec![reply(1, json!({"thread": {"id": "th"}})), began(ours), nf("item/autoApprovalReview/completed", json!({"threadId": "th", "turnId": "u1"})), ended(ours)], calls(), Vec::new(), Vec::new(), false);
        g.at = vec![0, 1];
        g
    };

    type Change = (&'static str, fn(&mut Got), Verdict);
    let table: Vec<(fn(&Got) -> Point, Got, Vec<Change>)> = vec![
        (judge_m26_frames, first.clone(), vec![
            ("its frames under our thread", |g| g.frames[6]["params"]["threadId"] = json!("th"), NotFound),
            ("no usage of its turn", |g| drop(g.frames.remove(7)), NotFound),
            ("no sub-agent", |g| drop(g.frames.remove(3)), Unknown),
        ]),
        (judge_m26_first, first, vec![
            ("idle at the sub-agent's end", |g| g.sent_at[2] = 9, NotFound),
            ("the message written at the sub-agent's end", |g| g.at[2] = 9, NotFound),
            ("the agent ends first", |g| g.frames.swap(8, 9), NotFound),
        ]),
        (|g| judge_m26_stop(false, g), stopped(false), vec![
            ("the sub-agent's turn interrupted", |g| g.written[2]["params"]["turnId"] = json!("s1"), NotFound),
            ("no interrupt", |g| drop(g.written.pop()), NotFound),
            ("the sub-agent's turn ends with ours", |g| g.frames[9]["params"]["turn"]["status"] = json!("interrupted"), NotFound),
        ]),
        (|g| judge_m26_stop(true, g), stopped(true), vec![
            ("no interrupt", |g| drop(g.written.pop()), NotFound),
            ("our turn goes on to its end", |g| g.frames[9]["params"]["turn"]["status"] = json!("completed"), NotFound),
        ]),
        (judge_m26_last, last.clone(), vec![
            ("idle at the sub-agent's end", |g| g.sent_at[2] = 10, NotFound),
            ("never idle", |g| g.sent.truncate(2), Unknown),
        ]),
        (judge_m26_asks, last.clone(), vec![
            ("under our thread", |g| g.frames[6]["params"]["threadId"] = json!("th"), NotFound),
            ("the command declined", |g| g.frames[8]["params"]["item"]["status"] = json!("declined"), NotFound),
            ("never taken", |g| drop(g.frames.remove(7)), Unknown),
            ("working up to the sub-agent's end", |g| g.sent_at[4] = 10, NotFound),
            ("no request", |g| drop(g.frames.remove(6)), Unknown),
        ]),
        (judge_m26_no_turn, last, vec![("a turn of ours at its end", |g| g.frames.insert(10, nf("turn/started", json!({"threadId": "th", "turn": {"id": "u9"}}))), NotFound)]),
        (judge_m26_review, review, vec![
            ("a turn of the reviewer's", |g| g.frames.insert(2, nf("turn/started", json!({"threadId": "rev", "turn": {"id": "r1"}}))), NotFound),
            ("no review", |g| drop(g.frames.remove(2)), Unknown),
        ]),
    ];
    table
        .into_iter()
        .flat_map(|(judge, base, changes)| {
            let measured = judge(&base);
            changes.into_iter().map(move |(why, edit, becomes)| {
                let mut g = base.clone();
                edit(&mut g);
                row("m26", &measured.name, why, measured.verdict(), judge(&g).verdict(), becomes)
            })
        })
        .collect()
}

// ---- Q0 to Q4 ---------------------------------------------------------------------------

/// The question feature, set at the thread's start as N2.0 set it.
fn feature_at_start() -> Value {
    json!({"config": {"features.default_mode_request_user_input": true}})
}

/// No request of `want` up to the turn's end: seen positively once the turn has ended.
fn no_request(f: &Frames, want: &str, turn_id: &str) -> Seen {
    let end = f.turn_end(turn_id).map(|e| e.0);
    match (f.request(0, want).map(|x| x.0).filter(|i| end.is_none_or(|e| *i < e)), end) {
        (Some(i), _) => Seen::No(format!("a request at {i}")),
        (None, Some(_)) => Seen::Yes("none up to the turn's end".into()),
        (None, None) => Seen::NotSeen("no request, no end".into()),
    }
}

fn async_questions() -> Value {
    json!([{"title": "Which shade?", "options": ["Blue", "Green"]}, {"title": "Why?"}])
}

/// What the client is told of them: a question the model gave no choices has `null` there.
fn async_questions_told() -> Value {
    json!([{"title": "Which shade?", "options": ["Blue", "Green"]}, {"title": "Why?", "options": null}])
}

/// Q0. Given: the model calls `request_user_input`, the question feature not set; and the
/// asynchronous question tool 0.174.0 offers, with and without the feature. Expected (OPEN 18):
/// no request to the client; the synchronous call's output tells the model the tool is
/// unavailable; the asynchronous one is accepted, its questions reach the client as an
/// `agentMessage` (`delivery: "async"`, the questions) and the turn goes on. 0.174.0: as
/// expected.
fn q0_question_without_the_feature(case: &Case) {
    for (label, sync, call, extra) in [
        ("Q0: request_user_input, the feature not set: no request", true, question_call("call_q", shade_question()), json!({})),
        ("request_user_input_async, the feature not set: no request, the message", false, stream::function("call_q", "request_user_input_async", json!({"questions": async_questions()})), json!({})),
        ("request_user_input_async, the feature set at the start: no request, the message", false, stream::function("call_q", "request_user_input_async", json!({"questions": async_questions()})), feature_at_start()),
    ] {
        let q = stream::Queue::new();
        q.call(call);
        let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), extra);
        // A question not seen within the window is not answered: one that came later holds
        // the turn, whose end is then not seen and fails the case.
        if let Some((_, f)) = r.codex.wait(m, WINDOW, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput") {
            r.codex.answer(&f["id"], json!({"answers": {}}));
        }
        r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        let frames = r.codex.close();
        case.point(judge_q0(label, sync, &frames, &turn_id, &outputs_of(&r.stream.calls(), "call_q")));
    }
}

fn judge_q0(label: &str, sync: bool, frames: &[Value], turn_id: &str, outputs: &[String]) -> Point {
    let f = Frames(frames);
    let told = |what: &str| Seen::is(Some(outputs.iter().any(|o| plain_text(o).contains(&plain_text(what)))), format!("{outputs:?}"));
    let p = Point::new(label).part("no request up to the turn's end", no_request(&f, "item/tool/requestUserInput", turn_id));
    let p = if sync {
        p.part("the model told it is unavailable", told("unavailable"))
    } else {
        let msg = f.item("completed", "call_q").map(|x| &x.1["params"]["item"]);
        p.part("the model given accepted", told("\"accepted\":true"))
            .part("the message, delivered async", Seen::eq(msg.map(|i| (str_at(i, "/type"), str_at(i, "/delivery"))), ("agentMessage", "async")))
            .part("the message's questions", Seen::eq(msg.map(|i| i["questions"].clone()), async_questions_told()))
    };
    p.part("the turn", Seen::eq(f.turn_end(turn_id).map(|e| e.1), "completed"))
}

fn counter_q0() -> Vec<Counter> {
    let msg = |delivery: &str| nf("item/completed", json!({"item": {"id": "call_q", "type": "agentMessage", "delivery": delivery, "questions": async_questions_told()}}));
    let req = rq(0, "item/tool/requestUserInput", json!({}));
    let done = turn_done("u1", "completed");
    let mut out = Vec::new();
    let n = "Q0: request_user_input, the feature not set: no request";
    let told = vec!["request_user_input is unavailable in Default mode".to_string()];
    let v = |f: &[Value], o: &[String]| judge_q0(n, true, f, "u1", o).verdict();
    out.push(row("q0", n, "the request sent", v(&[done.clone()], &told), v(&[req.clone(), done.clone()], &told), NotFound));
    out.push(row("q0", n, "the model told nothing", v(&[done.clone()], &told), v(&[done.clone()], &[]), NotFound));
    for n in ["request_user_input_async, the feature not set: no request, the message", "request_user_input_async, the feature set at the start: no request, the message"] {
        let told = vec!["{\"accepted\":true}".to_string()];
        let v = |f: &[Value], o: &[String]| judge_q0(n, false, f, "u1", o).verdict();
        out.push(row("q0", n, "the message not async", v(&[msg("async"), done.clone()], &told), v(&[msg("sync"), done.clone()], &told), NotFound));
        out.push(row("q0", n, "the turn not ended", v(&[msg("async"), done.clone()], &told), v(&[msg("async")], &told), Unknown));
    }
    out
}

/// Q1. Given: the feature set at the thread's start; a question with choices, one with
/// "other" and no choices, a secret one, a blocking one. Expected: a request
/// `item/tool/requestUserInput` of the turn, for the call's item, with the question's fields as
/// the call gave them. 0.174.0: with choices as expected (`isOther` true, `isBlocking` false,
/// `autoResolutionMs` null); a question with no choices is refused before it is asked ("requires
/// non-empty options": not triggered, baseline only); `is_secret` is not carried (`isSecret`
/// false); no blocking question can be made (not triggered, baseline only).
fn q1_question_with_the_feature(case: &Case) {
    let mut other = shade_question();
    other[0]["options"] = json!([]);
    let mut secret = shade_question();
    secret[0]["is_secret"] = json!(true);
    let mut blocking = Vec::new();
    for (label, qs) in [("with choices", shade_question()), ("no choices (other)", other), ("secret (is_secret passed)", secret)] {
        let q = stream::Queue::new();
        q.call(question_call("call_q", qs.clone()));
        let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
        let req = r.codex.wait(m, STEP, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput").map(|x| x.1);
        if let Some(f) = &req {
            blocking.push(f["params"]["isBlocking"].clone());
            r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": ["Blue"]}}}));
        }
        r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        let frames = r.codex.close();
        case.point(judge_q1(&format!("Q1 {label}"), &qs, &frames, &turn_id, &outputs_of(&r.stream.calls(), "call_q")));
    }
    let made = if blocking.iter().any(|b| *b == json!(true)) { Seen::Yes("a question frame with isBlocking true".into()) } else { Seen::No(format!("every question frame: isBlocking {blocking:?}")) };
    case.point(Point::new("Q1 a blocking question").trigger("a blocking question can be made", made).part("isBlocking true", Seen::Yes(String::new())));
}

/// The request's question fields as the call gave them (`is_secret` as `isSecret`, false when
/// not given).
fn judge_q1(label: &str, given: &Value, frames: &[Value], turn_id: &str, outputs: &[String]) -> Point {
    let f = Frames(frames);
    let req = f.request(0, "item/tool/requestUserInput").map(|x| x.1);
    let trigger = match (req, f.turn_end(turn_id)) {
        (Some(_), _) => Seen::Yes(String::new()),
        (None, Some(_)) => Seen::No(format!("the turn ended with no request; the call's output {outputs:?}")),
        (None, None) => Seen::NotSeen("no request, no end".into()),
    };
    let mut p = Point::new(label).trigger("the request", trigger);
    let Some(req) = req else { return p.part("-", Seen::NotSeen(String::new())) };
    let got = req["params"]["questions"].as_array().cloned().unwrap_or_default();
    let want = given.as_array().cloned().unwrap_or_default();
    p = p.part("of the turn", Seen::eq(req.pointer("/params/turnId").and_then(Value::as_str), turn_id)).part("for the call's item", Seen::eq(req.pointer("/params/itemId").and_then(Value::as_str), "call_q")).part("as many questions", Seen::eq(Some(got.len()), want.len()));
    for (g, w) in got.iter().zip(&want) {
        for k in ["id", "header", "question", "options"] {
            p = p.part(&format!("{} {k}", w["id"]), Seen::eq(Some(&g[k]), &w[k]));
        }
        p = p.part(&format!("{} isSecret", w["id"]), Seen::eq(g["isSecret"].as_bool(), w["is_secret"].as_bool().unwrap_or(false)));
    }
    p.note(format!("isBlocking {}, autoResolutionMs {}, isOther {:?}", req["params"]["isBlocking"], req["params"]["autoResolutionMs"], got.iter().map(|g| g["isOther"].clone()).collect::<Vec<_>>()))
}

fn counter_q1() -> Vec<Counter> {
    let asked = |q: Value| rq(0, "item/tool/requestUserInput", json!({"turnId": "u1", "itemId": "call_q", "questions": q}));
    let as_sent = json!([{"id": "shade", "header": "Shade", "question": "Which shade?", "isOther": true, "isSecret": false, "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}]);
    let mut renamed = as_sent.clone();
    renamed[0]["question"] = json!("Which colour?");
    let mut secret = shade_question();
    secret[0]["is_secret"] = json!(true);
    let mut secret_sent = as_sent.clone();
    secret_sent[0]["isSecret"] = json!(true);
    let done = turn_done("u1", "completed");
    let v = |n: &str, given: &Value, f: Vec<Value>| judge_q1(n, given, &f, "u1", &[]).verdict();
    let n1 = "Q1 with choices";
    let n2 = "Q1 secret (is_secret passed)";
    vec![
        row("q1", n1, "the question's text changed", v(n1, &shade_question(), vec![asked(as_sent.clone()), done.clone()]), v(n1, &shade_question(), vec![asked(renamed), done.clone()]), NotFound),
        row("q1", n1, "no request, the turn ended", v(n1, &shade_question(), vec![asked(as_sent.clone()), done.clone()]), v(n1, &shade_question(), vec![done.clone()]), Verdict::NotTriggered),
        row("q1", n2, "isSecret carried", v(n2, &secret, vec![asked(as_sent), done.clone()]), v(n2, &secret, vec![asked(secret_sent), done]), Found),
    ]
}

/// Q2's and Q3's one script: the question's call, then further work (a command that leaves a
/// file), then a message. The pair built to tell what `isBlocking` means.
fn question_script() -> stream::Queue {
    let q = stream::Queue::new();
    q.push(stream::items("resp_q", vec![question_call("call_q", shade_question())]));
    q.push(stream::items("resp_more", vec![stream::command("call_more", "echo further > further.txt")]));
    q.push(stream::items("resp_end", vec![stream::message("msg_end", "done")]));
    q
}

/// A run of `question_script` with the question left open one window: the run, the question's
/// request and the turn's id.
fn question_left(case: &Case) -> (Run, Value, String) {
    let q = question_script();
    let (r, _t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
    let (_, f) = r.codex.wait(m, STEP, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput").unwrap_or_else(|| point::broken("no question request came"));
    std::thread::sleep(WINDOW);
    (r, f, turn_id)
}

/// The question left open (`isBlocking: false`): the turn goes on without an answer: the further
/// work starts after the question's frame, by their sequence in the stream.
fn judge_q2(label: &str, frames: &[Value], req: &Value, turn_id: &str) -> Point {
    let f = Frames(frames);
    let qi = f.find(0, |x| x.get("id") == req.get("id") && method(x) == "item/tool/requestUserInput").map(|x| x.0).unwrap_or_else(|| point::broken("the question is not among the frames"));
    let more = f.find(qi, |x| method(x) == "item/started" && str_at(x, "/params/item/id") == "call_more").map(|x| x.0);
    let end = f.turn_end(turn_id).map(|e| e.0).filter(|e| *e > qi);
    let res = f.resolved(&req["id"]).into_iter().find(|i| *i > qi);
    let goes_on = match (more, end) {
        (Some(i), _) => Seen::Yes(format!("the further work started at {i}, the question at {qi}")),
        (None, Some(e)) => Seen::No(format!("the turn ended at {e} without it")),
        (None, None) => Seen::NotSeen(format!("nothing after the question at {qi} within the window")),
    };
    Point::new(label)
        .trigger("a question not blocking", Seen::eq(req.pointer("/params/isBlocking").and_then(Value::as_bool), false))
        .part("the further work goes on without an answer", goes_on)
        .note(format!("resolved by Codex at {res:?}"))
}

fn counter_q2() -> Vec<Counter> {
    let req = rq(0, "item/tool/requestUserInput", json!({"isBlocking": false}));
    let started = nf("item/started", json!({"item": {"id": "call_more"}}));
    let mut out = Vec::new();
    for (case, n) in [("q2", "Q2 the question unanswered, one window"), ("q4", "Q4 (its Q2 run)")] {
        let v = |f: Vec<Value>| judge_q2(n, &f, &req, "u1").verdict();
        out.push(row(case, n, "the further work went on", v(vec![req.clone()]), v(vec![req.clone(), started.clone()]), Found));
        out.push(row(case, n, "the turn ended without it", v(vec![req.clone()]), v(vec![req.clone(), turn_done("u1", "completed")]), NotFound));
    }
    out
}

/// Q2. Given: the model asks a question and has a command and a message to follow; the
/// question is not answered. Expected (`isBlocking: false`): the turn goes on without an
/// answer. 0.174.0: within the window nothing after the question: unknown, and with Q3 a
/// contradiction of `isBlocking: false`.
fn q2_question_unanswered(case: &Case) {
    let (r, f, turn_id) = question_left(case);
    let frames = r.codex.close();
    case.point(judge_q2("Q2 the question unanswered, one window", &frames, &f, &turn_id));
}

/// Q3. Given: Q2's script, the question answered while its turn runs (three runs); the control
/// ends the same question by an interrupt. Expected: the answer reaches the model, the further
/// work runs (its command completes, exit 0, and leaves its file), and a frame names the
/// answered question; in the control the further work does not run: its command never starts
/// and leaves no file, while the same command runs in the answered runs (the positive
/// control). 0.174.0: the further work runs in each answered run and not in the control; the
/// answer is in the call's output to the model; no frame beside `resolved` names the request
/// or its item (no row of proof).
fn q3_question_answered(case: &Case) {
    let mut runs = Vec::new();
    for k in 0..4 {
        let control = k == 3;
        let q = question_script();
        let (mut r, t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
        let (_, f) = r.codex.wait(m, STEP, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput").unwrap_or_else(|| point::broken("no question request came"));
        let text = format!("MEASURED-ANSWER-{k}");
        if control {
            r.codex.call("turn/interrupt", json!({"threadId": t, "turnId": turn_id})).unwrap_or_else(|e| point::broken(e));
        } else {
            r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": [text]}}}));
        }
        r.codex.turn_end(m, Some(&turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
        std::thread::sleep(WINDOW);
        let file = r.home.work.join("further.txt").try_exists().unwrap_or_else(|e| point::broken(format!("further.txt: {e}")));
        let frames = r.codex.close();
        let given = outputs_of(&r.stream.calls(), "call_q").iter().any(|o| o.contains(&text));
        runs.push(Q3Run { control, frames, req: f, turn_id, given, file });
    }
    for p in judge_q3(&runs) {
        case.point(p);
    }
}

struct Q3Run {
    control: bool,
    frames: Vec<Value>,
    req: Value,
    turn_id: String,
    /// The answer's text in the call's output to the model.
    given: bool,
    /// The further work's file, left in the working directory.
    file: bool,
}

/// The frames after the question's that name its request or its item, beside `resolved`.
fn naming(run: &Q3Run) -> std::collections::BTreeSet<String> {
    let f = Frames(&run.frames);
    let item = str_at(&run.req, "/params/itemId");
    let qi = f.find(0, |x| x.get("id") == run.req.get("id") && method(x) == "item/tool/requestUserInput").map(|x| x.0).unwrap_or_else(|| point::broken("the question is not among the frames"));
    f.all(qi + 1, |x| method(x) != "serverRequest/resolved" && (x.to_string().contains(&format!("\"{item}\"")) || x.pointer("/params/requestId") == run.req.get("id"))).into_iter().map(|(_, x)| format!("{} {}", method(x), str_at(x, "/params/item/type"))).collect()
}

fn judge_q3(runs: &[Q3Run]) -> Vec<Point> {
    let mut out = Vec::new();
    for (k, run) in runs.iter().enumerate() {
        let f = Frames(&run.frames);
        let ended = f.turn_end(&run.turn_id).is_some();
        let done = f.item("completed", "call_more").map(|x| x.1);
        let exit = done.and_then(|d| d.pointer("/params/item/exitCode")).and_then(Value::as_i64);
        let ran = match (done, ended) {
            (Some(_), _) => Seen::is(Some(exit == Some(0) && run.file), format!("exit {exit:?}, its file {}", run.file)),
            (None, true) => Seen::No(format!("no item/completed of it up to the turn's end; its file {}", run.file)),
            (None, false) => Seen::NotSeen("no end".into()),
        };
        if run.control {
            // Read of the command itself, every frame that names it: it never started nor
            // completed, it left no file; and the same command does run when the question is
            // answered (the positive control).
            let started = f.item("started", "call_more").map(|x| x.0);
            let never = match (started, done.is_some(), ended) {
                (Some(i), _, _) => Seen::No(format!("item/started at {i}")),
                (None, true, _) => Seen::No(format!("item/completed with no item/started, exit {exit:?}")),
                (None, false, true) => Seen::Yes("no item/started nor item/completed up to the turn's end".into()),
                (None, false, false) => Seen::NotSeen("no end".into()),
            };
            let control_ok = runs.iter().filter(|r| !r.control).all(|r| {
                let g = Frames(&r.frames);
                let e = g.item("completed", "call_more").and_then(|x| x.1.pointer("/params/item/exitCode")).and_then(Value::as_i64);
                g.item("started", "call_more").is_some() && e == Some(0) && r.file
            });
            out.push(
                Point::new("Q3 control, interrupted with no answer: the further work did not run")
                    .part("the same command runs when answered", if control_ok { Seen::Yes(String::new()) } else { Seen::NotSeen("not in every answered run".into()) })
                    .part("the command never started", never)
                    .part("its file not left", Seen::is(Some(!run.file), ""))
                    .part("the turn interrupted", Seen::eq(f.turn_end(&run.turn_id).map(|e| e.1), "interrupted")),
            );
        } else {
            out.push(Point::new(format!("Q3 answered, run {}: the further work ran", k + 1)).part("the command completed, exit 0, its file left", ran).part("the answer reached the model", Seen::is(Some(run.given), "")));
        }
    }
    let answered: Vec<&Q3Run> = runs.iter().filter(|r| !r.control).collect();
    let control: Vec<&Q3Run> = runs.iter().filter(|r| r.control).collect();
    let common = answered.iter().map(|r| naming(r)).reduce(|a, b| a.intersection(&b).cloned().collect()).unwrap_or_default();
    let in_control = control.iter().map(|r| naming(r)).fold(std::collections::BTreeSet::new(), |a, b| a.union(&b).cloned().collect());
    let proof: Vec<&String> = common.difference(&in_control).collect();
    out.push(
        Point::new("Q3 a row of proof: text at the model, a frame in every answered run, absent from the control")
            .part("the text at the model in every answered run", Seen::is(Some(answered.iter().all(|r| r.given)), ""))
            .part("a frame in every answered run, absent from the control", Seen::is(Some(!proof.is_empty()), format!("{proof:?}"))),
    );
    out
}

fn counter_q4() -> Vec<Counter> {
    let req = rq(0, "item/tool/requestUserInput", json!({"itemId": "call_q"}));
    let n = "Q4 answered after the turn completed";
    let v = |f: Vec<Value>, open: usize, answered: bool| judge_q4(&f, open, answered, &req, "u1").verdict();
    // As 0.174.0 sent them: the question, and within the window no end: no answer sent.
    let base = v(vec![req.clone()], 1, false);
    let after = || vec![resolved_of(0), nf("turn/started", json!({"turn": {"id": "u2"}}))];
    let late = |end: &str| [vec![req.clone(), turn_done("u1", end)], after()].concat();
    vec![
        row("q4", n, "the turn ended interrupted, not completed", base, v(vec![req.clone(), turn_done("u1", "interrupted")], 2, false), Verdict::NotTriggered),
        row("q4", n, "the late answer resolved, then a turn started", base, v(late("completed"), 2, true), NotFound),
        same("q4", n, "no answer sent; at the close the turn completed, it resolved, a turn started", base, v([vec![req.clone()], late("completed")[1..].to_vec()].concat(), 1, false)),
    ]
}

fn counter_q3() -> Vec<Counter> {
    let req = rq(0, "item/tool/requestUserInput", json!({"itemId": "call_q"}));
    let run = |control: bool, more: Option<(&str, i64)>, extra: Option<Value>, file: bool| {
        let mut frames = vec![req.clone()];
        frames.extend(extra);
        if let Some((s, e)) = more {
            frames.push(nf("item/started", json!({"item": {"id": "call_more"}})));
            frames.push(nf("item/completed", json!({"item": {"id": "call_more", "status": s, "exitCode": e}})));
        }
        frames.push(turn_done("u1", if control { "interrupted" } else { "completed" }));
        Q3Run { control, frames, req: req.clone(), turn_id: "u1".into(), given: !control, file }
    };
    let answered = || run(false, Some(("completed", 0)), None, true);
    let base = || vec![answered(), answered(), answered(), run(true, None, None, false)];
    let mut out = Vec::new();
    for k in 0..3 {
        let n = format!("Q3 answered, run {}: the further work ran", k + 1);
        let mut c = base();
        c[k] = run(false, Some(("failed", 1)), None, false);
        out.push(row("q3", &n, "the command failed", verdict_of(&judge_q3(&base()), &n), verdict_of(&judge_q3(&c), &n), NotFound));
    }
    let n = "Q3 control, interrupted with no answer: the further work did not run";
    let mut c = base();
    c[3] = run(true, Some(("failed", 1)), None, false);
    out.push(row("q3", n, "the control's command started and failed", verdict_of(&judge_q3(&base()), n), verdict_of(&judge_q3(&c), n), NotFound));
    let mut c = base();
    c[3] = run(true, None, Some(nf("item/completed", json!({"item": {"id": "call_more", "status": "failed", "exitCode": 1}}))), false);
    out.push(row("q3", n, "the control's command completed (exit 1) with no started", verdict_of(&judge_q3(&base()), n), verdict_of(&judge_q3(&c), n), NotFound));
    let mut c = base();
    c[0] = run(false, Some(("failed", 1)), None, false);
    out.push(row("q3", n, "the command does not run even when answered", verdict_of(&judge_q3(&base()), n), verdict_of(&judge_q3(&c), n), Unknown));
    let n = "Q3 a row of proof: text at the model, a frame in every answered run, absent from the control";
    let proof = || Some(nf("item/completed", json!({"item": {"id": "call_q", "type": "userInputResponse"}})));
    let c = vec![run(false, Some(("completed", 0)), proof(), true), run(false, Some(("completed", 0)), proof(), true), run(false, Some(("completed", 0)), proof(), true), run(true, None, None, false)];
    out.push(row("q3", n, "a frame names the answered item in every answered run", verdict_of(&judge_q3(&base()), n), verdict_of(&judge_q3(&c), n), Found));
    out
}

/// F0's run `k` as 0.174.0 answers it: the list as the layers set the value, the request
/// exactly when it is on, the user file's layer in `config/read` with the made-up secret.
fn f0_base(k: usize, file: Option<bool>, layer: Layer, resume: bool) -> F0Run {
    let name = "default_mode_request_user_input";
    let on = f0_expected(file, layer);
    let page = |enabled: bool, next: Option<&str>| json!({"data": [{"name": name, "enabled": enabled}], "nextCursor": next});
    let features = match file {
        Some(v) => json!({ name: v }),
        None => json!({}),
    };
    let mut frames = Vec::new();
    if on {
        frames.push(rq(0, "item/tool/requestUserInput", json!({})));
    }
    frames.push(turn_done("u1", "completed"));
    F0Run {
        label: format!("F0 run {k} (file {file:?}, {layer:?}{})", if resume { ", resumed" } else { "" }),
        file,
        layer,
        refused: None,
        before: vec![page(file.unwrap_or(FEATURE_DEFAULT), None)],
        with: (vec![page(on, None)], None),
        small: (k <= 2).then(|| (1, vec![json!({"data": [], "nextCursor": "c"}), page(on, None)], None)),
        config: Some(Ok(json!({"layers": [{"name": {"type": "user"}, "config": {"features": features, "secret": codex::home::SENTINEL}}]}))),
        frames,
        turn_id: "u1".into(),
        outputs: if on { vec![] } else { vec!["request_user_input is unavailable in Default mode".into()] },
    }
}

/// Q4. Given: a question still open when its turn completed, answered then. Expected: the late
/// answer is taken (resolved) and starts no turn. 0.174.0: no turn completed with its question
/// open within the window: unknown (baseline only).
fn q4_question_answered_late(case: &Case) {
    let (mut r, f, turn_id) = question_left(case);
    let at = r.codex.mark();
    let open = r.codex.frames()[..at].to_vec();
    // The late answer is sent only after a turn that completed (its status read) with the
    // question open; any other end is not this case's trigger, and the judge says so.
    let completed = Frames(&open).turn_end(&turn_id).is_some_and(|e| e.1 == "completed") && Frames(&open).resolved(&f["id"]).is_empty();
    if completed {
        r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": ["MEASURED-LATE-ANSWER"]}}}));
        std::thread::sleep(WINDOW);
    }
    let frames = r.codex.close();
    case.point(judge_q2("Q4 (its Q2 run)", &open, &f, &turn_id));
    case.point(judge_q4(&frames, at, completed, &f, &turn_id));
}

/// The turn ended with the question open (no `resolved` before the end), then the answer: it is
/// resolved and no turn starts. The trigger is read in the frames before the answer's place
/// (`open`); what came after is read only when the answer was sent there: of an answer never
/// sent, nothing that arrived later (at the close) is a verdict.
fn judge_q4(frames: &[Value], open: usize, answered: bool, req: &Value, turn_id: &str) -> Point {
    let before = Frames(&frames[..open]);
    let end = before.turn_end(turn_id);
    let res = before.resolved(&req["id"]);
    let trigger = match (end, res.first()) {
        (None, Some(r)) => Seen::No(format!("resolved at {r}, before any end")),
        (Some((e, _)), Some(r)) if *r < e => Seen::No(format!("resolved at {r}, before the end at {e}")),
        (Some((e, status)), _) if status != "completed" => Seen::No(format!("the turn ended {status} at {e}")),
        (Some((e, _)), _) => Seen::Yes(format!("the turn completed at {e} with it open")),
        (None, None) => Seen::NotSeen("the turn did not end within the window".into()),
    };
    let p = Point::new("Q4 answered after the turn completed").trigger("the turn completed with the question open", trigger);
    if !answered {
        let none = || Seen::NotSeen("no late answer was sent".into());
        return p.part("the late answer resolved", none()).part("no turn started", none());
    }
    let f = Frames(frames);
    let started = f.find(open, |x| method(x) == "turn/started").map(|x| x.0);
    p.part("the late answer resolved", if f.resolved(&req["id"]).iter().any(|r| *r >= open) { Seen::Yes(String::new()) } else { Seen::NotSeen("no resolved within the window".into()) })
        .part("no turn started", match started { Some(i) => Seen::No(format!("a turn started at {i}")), None => Seen::NotSeen("none within the window".into()) })
}

// ---- F0 ---------------------------------------------------------------------------------

/// Where the feature's value is put in one run of F0.
#[derive(Clone, Copy, Debug)]
enum Layer {
    None,
    Profile(bool),
    Project(bool),
    StartConfig(bool),
}

/// The feature's entry in a list reply: its place on the page and the entry.
fn entry_of<'a>(reply: &'a Value, name: &str) -> Option<(usize, &'a Value)> {
    reply["data"].as_array()?.iter().enumerate().find(|(_, e)| e["name"] == name)
}

/// The list read with `thread` (none: without one), continued by its cursor to the end,
/// with `limit` when given: the replies (each kept whole) and the error that ended it, if any.
fn list(c: &mut Codex, thread: Option<&str>, limit: Option<u64>) -> (Vec<Value>, Option<Value>) {
    let mut cursor: Option<Value> = None;
    let mut replies = Vec::new();
    loop {
        let mut p = json!({});
        if let Some(t) = thread {
            p["threadId"] = json!(t);
        }
        if let Some(l) = limit {
            p["limit"] = json!(l);
        }
        if let Some(cu) = &cursor {
            p["cursor"] = cu.clone();
        }
        match c.call("experimentalFeature/list", p) {
            Err(e) => return (replies, Some(e)),
            Ok(r) => {
                let next = r.get("nextCursor").filter(|v| !v.is_null()).cloned();
                replies.push(r);
                match next {
                    Some(n) if replies.len() < 50 => cursor = Some(n),
                    Some(_) => return (replies, Some(json!("over 50 pages"))),
                    None => return (replies, None),
                }
            }
        }
    }
}

/// The feature's entry along the pages: the page (from 1) and the entry.
fn entry_in(replies: &[Value], name: &str) -> Option<(usize, Value)> {
    replies.iter().enumerate().find_map(|(k, r)| entry_of(r, name).map(|(_, e)| (k + 1, e.clone())))
}

/// The feature's default when nothing sets it: off (Q0: the tool is unavailable without it).
const FEATURE_DEFAULT: bool = false;

/// What one run of F0 is expected to read: the value of the most specific layer that sets it.
fn f0_expected(file: Option<bool>, layer: Layer) -> bool {
    match layer {
        Layer::StartConfig(v) | Layer::Project(v) | Layer::Profile(v) => v,
        Layer::None => file.unwrap_or(FEATURE_DEFAULT),
    }
}

/// The version's own refusal of a profile selected in the configuration file.
fn profile_refused(e: &Value) -> bool {
    let m = e["message"].as_str().unwrap_or("");
    m.contains("legacy `profile") && m.contains("no longer supported")
}

/// What one run of F0 collected.
struct F0Run {
    label: String,
    file: Option<bool>,
    layer: Layer,
    /// `thread/start` refused the configuration: the binary's own answer.
    refused: Option<Value>,
    /// The list before the thread's start, without its id.
    before: Vec<Value>,
    /// The list with the thread's id, and the error that ended it.
    with: (Vec<Value>, Option<Value>),
    /// The same with a small limit (runs 1 and 2), the limit.
    small: Option<(u64, Vec<Value>, Option<Value>)>,
    /// `config/read` with its layers (tests only: what such a read would journal).
    config: Option<Result<Value, Value>>,
    frames: Vec<Value>,
    turn_id: String,
    outputs: Vec<String>,
}

fn f0_one(case: &Case, k: usize, name: &str, file: Option<bool>, layer: Layer, resume: bool) -> F0Run {
    let q = stream::Queue::new();
    let stream_ = Stream::start(case.rec.clone(), q.script());
    let reports = tempfile::tempdir().unwrap();
    case.rec.hide(reports.path().canonicalize().unwrap().to_str().unwrap(), "<reports>");
    let feat = file.map(|v| format!("{name} = {v}")).unwrap_or_default();
    let mut top = String::new();
    let mut tables = mcp_table("secretkeeper", &reports.path().join("r.jsonl"), &format!("env = {{ MEASURE_SECRET = \"{}\" }}", codex::home::SENTINEL));
    if let Layer::Profile(v) = layer {
        top = "profile = \"measured\"".into();
        tables.push_str(&format!("\n[profiles.measured.features]\n{name} = {v}\n"));
    }
    let home = Home::new(&case.rec, &stream_.base_url(), &top, &feat, &tables);
    if let Layer::Project(v) = layer {
        std::fs::create_dir_all(home.work.join(".codex")).unwrap();
        std::fs::write(home.work.join(".codex/config.toml"), format!("[features]\n{name} = {v}\n")).unwrap();
        home.append(&format!("[projects.\"{}\"]\ntrust_level = \"trusted\"\n", home.work_str()));
    }
    let mut extra = json!({"config": {"shell_environment_policy.set": five(TOKEN)}});
    if let Layer::StartConfig(v) = layer {
        extra["config"][format!("features.{name}")] = json!(v);
    }
    let label = format!("F0 run {k} (file {file:?}, {layer:?}{})", if resume { ", resumed" } else { "" });
    let mut c = start(case, &home, true, &[]);
    let (before, err) = list(&mut c, None, None);
    let mut run = F0Run { label, file, layer, refused: None, before, with: (Vec::new(), None), small: None, config: None, frames: Vec::new(), turn_id: String::new(), outputs: Vec::new() };
    // A configuration the version refuses by its own known answer, to the list or to the
    // start: the run is not made. Any other error is a run that could not collect.
    let started = match err {
        Some(e) => Err(e),
        None => c.call("thread/start", thread_params(&home, "user", extra.clone())),
    };
    let t = match started {
        Err(e) if profile_refused(&e) => {
            run.refused = Some(e);
            run.frames = c.close();
            return run;
        }
        Err(e) => point::broken(format!("{}: {e}", run.label)),
        Ok(s) => str_at(&s, "/thread/id").to_string(),
    };
    if resume {
        // A thread with no turn has nothing to resume from.
        let m = c.mark();
        let first = turn(&mut c, &t, "hello", &format!("act-f0-{k}-first"));
        c.turn_end(m, Some(&first), STEP).unwrap_or_else(|| point::broken("the first turn did not end"));
        c.close();
        c = start(case, &home, true, &[]);
        let mut p = thread_params(&home, "user", extra.clone());
        p["threadId"] = json!(t);
        c.call("thread/resume", p).unwrap_or_else(|e| point::broken(e));
    }
    // Once the thread exists, every read is owed an answer: an error of the list (any page,
    // the small limit's too) or of config/read is a run that could not collect.
    run.with = list(&mut c, Some(&t), None);
    if let Some(e) = &run.with.1 {
        point::broken(format!("{}: the list with the thread: {e}", run.label));
    }
    if k <= 2 {
        // The entry's place on the first page as the limit: it then lies on a later page. Not
        // on the first page (place 0, limit 1): the list's own point already reads it.
        let place = run.with.0.first().and_then(|r| entry_of(r, name)).map(|x| x.0).unwrap_or(0);
        let limit = place.max(1) as u64;
        let (r2, e2) = list(&mut c, Some(&t), Some(limit));
        if let Some(e) = &e2 {
            point::broken(format!("{}: the list with limit {limit}: {e}", run.label));
        }
        run.small = Some((limit, r2, e2));
    }
    let config = c.call("config/read", json!({"cwd": home.work_str(), "includeLayers": true})).unwrap_or_else(|e| point::broken(format!("{}: config/read: {e}", run.label)));
    run.config = Some(Ok(config));
    q.call(question_call("call_q", shade_question()));
    let m = c.mark();
    run.turn_id = turn(&mut c, &t, "ask", &format!("act-f0-{k}"));
    // A question not seen within the window is not answered: one that came later holds the
    // turn, whose end is then not seen and fails the case.
    if let Some((_, f)) = c.wait(m, WINDOW, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput") {
        c.answer(&f["id"], json!({"answers": {"shade": {"answers": ["Blue"]}}}));
    }
    c.turn_end(m, Some(&run.turn_id), STEP).unwrap_or_else(|| point::broken("the turn did not end"));
    run.frames = c.close();
    // The secret keeper's own faults fail the case.
    codex::mcp::reports(&reports.path().join("r.jsonl"));
    run.outputs = outputs_of(&stream_.calls(), "call_q");
    run
}

/// One run: the list's entry (followed along the cursor) says enabled exactly as the layers
/// set it; the question reaches the client exactly then (else the model is told the tool is
/// unavailable); the list without the thread gives the user file's value; with a small limit the
/// entry is on a later page with the same value; `config/read` shows the user file's layer with
/// its value and the made-up secret (the positive control), and no list reply carries it.
fn judge_f0_run(name: &str, run: &F0Run) -> Point {
    let p = Point::new(&run.label);
    if let Some(e) = &run.refused {
        return p.trigger("the version takes the configuration", Seen::No(format!("refused: {e}"))).part("-", Seen::NotSeen(String::new()));
    }
    let want = f0_expected(run.file, run.layer);
    let f = Frames(&run.frames);
    let enabled = |rs: &[Value]| entry_in(rs, name).and_then(|(_, e)| e["enabled"].as_bool());
    let mut p = p.part("the list's error", Seen::eq(Some(run.with.1.clone()), None)).part("the list says enabled", Seen::eq(enabled(&run.with.0), want)).part("before the thread: the user file's value", Seen::eq(enabled(&run.before), run.file.unwrap_or(FEATURE_DEFAULT)));
    let came = f.request(0, "item/tool/requestUserInput").is_some();
    let ended = f.turn_end(&run.turn_id).is_some();
    let unavailable = run.outputs.iter().any(|o| o.contains("unavailable"));
    p = p.part("the question reaches the client", Seen::is(if came || ended { Some(came == want && (came || unavailable)) } else { None }, format!("request {came}, the model told unavailable {unavailable}")));
    if let Some((limit, r2, e2)) = &run.small {
        let page = entry_in(r2, name).map(|x| x.0);
        p = p.part(&format!("with limit {limit}: the entry on a later page, the same value"), Seen::is(Some(e2.is_none() && page.is_some_and(|k| k > 1) && enabled(r2) == Some(want)), format!("page {page:?} of {}, error {e2:?}", r2.len())));
    }
    let cfg = run.config.as_ref().and_then(|c| c.as_ref().ok());
    let user = cfg.and_then(|c| c["layers"].as_array()?.iter().find(|l| l["name"]["type"] == "user").cloned());
    p = p.part("config/read: the user file's layer holds its value", Seen::eq(user.as_ref().map(|l| l["config"]["features"].get(name).and_then(Value::as_bool)), run.file));
    let in_cfg = cfg.is_some_and(|c| c.to_string().contains(codex::home::SENTINEL));
    let lists = run.before.iter().chain(&run.with.0).chain(run.small.iter().flat_map(|s| &s.1));
    let in_list = lists.clone().any(|r| r.to_string().contains(codex::home::SENTINEL));
    p.part("the made-up secret in config/read (the control)", Seen::is(Some(in_cfg), ""))
        .part("the made-up secret in no list reply", if in_cfg { Seen::is(Some(!in_list), format!("{} replies", lists.count())) } else { Seen::NotSeen("the control did not show it".into()) })
}

fn counter_f0() -> Vec<Counter> {
    let name = "default_mode_request_user_input";
    let mut out = Vec::new();
    let names: Vec<String> = vec!["a".into(), name.into()];
    out.push(row("f0", "the feature's entry in the list", "the entry missing", judge_f0_entry(&names, 2, None).verdict(), judge_f0_entry(&names[..1], 2, None).verdict(), NotFound));
    let runs: [(usize, Option<bool>, Layer, bool); 8] = [
        (1, Some(true), Layer::None, false),
        (2, Some(false), Layer::None, false),
        (3, None, Layer::None, false),
        (4, Some(true), Layer::None, true),
        (5, Some(false), Layer::None, true),
        (8, Some(false), Layer::Project(true), false),
        (9, Some(true), Layer::Project(false), false),
        (10, None, Layer::StartConfig(true), false),
    ];
    for (k, file, layer, resume) in runs {
        let b = f0_base(k, file, layer, resume);
        let n = b.label.clone();
        let v = |r: F0Run| judge_f0_run(name, &r).verdict();
        let on = f0_expected(file, layer);
        let mut c = f0_base(k, file, layer, resume);
        c.with.0 = vec![json!({"data": [{"name": name, "enabled": !on}]})];
        out.push(row("f0", &n, "the list says the other value", v(f0_base(k, file, layer, resume)), v(c), NotFound));
        let mut c = f0_base(k, file, layer, resume);
        c.with.0 = vec![json!({"data": [{"name": name, "enabled": on, "x": codex::home::SENTINEL}]})];
        out.push(row("f0", &n, "the secret in a list reply", v(f0_base(k, file, layer, resume)), v(c), NotFound));
        let mut c = f0_base(k, file, layer, resume);
        c.config = Some(Ok(json!({"layers": []})));
        out.push(row("f0", &n, "the control without the secret", v(b), v(c), NotFound));
    }
    out
}

/// F0. Given: ten runs that set the question feature in different places (the user file, a
/// profile, the project's file, the thread's configuration; at a start and a resume), each
/// reading `experimentalFeature/list` (followed along its cursor) with the thread's id and then
/// asking a question; a made-up secret in the user file. Expected: the list says whether the
/// feature is on exactly where a question reaches the client, as the layers set it. 0.174.0:
/// as expected in each of the eight runs made; the list without a thread's id gives only the user
/// file's value; the made-up secret appears in `config/read` (which the product never calls)
/// and in no list reply. A profile selected in the user file is refused by `thread/start`
/// ("legacy profile ... no longer supported"): runs 6 and 7 not triggered (baseline only).
fn f0_question_feature_readable(case: &Case) {
    // The feature's name, from the list itself, followed along its cursor.
    let mut r = run(case, once(vec![]), Config::default());
    let (all, err) = list(&mut r.codex, None, None);
    r.codex.close();
    let names: Vec<String> = all.iter().flat_map(|p| p["data"].as_array().cloned().unwrap_or_default()).filter_map(|e| e["name"].as_str().map(str::to_string)).collect();
    let name = "default_mode_request_user_input";
    case.point(judge_f0_entry(&names, all.len(), err));
    if !names.iter().any(|n| n == name) {
        return;
    }
    let runs: [(Option<bool>, Layer, bool); 10] = [
        (Some(true), Layer::None, false),
        (Some(false), Layer::None, false),
        (None, Layer::None, false),
        (Some(true), Layer::None, true),
        (Some(false), Layer::None, true),
        (Some(false), Layer::Profile(true), false),
        (Some(true), Layer::Profile(false), false),
        (Some(false), Layer::Project(true), false),
        (Some(true), Layer::Project(false), false),
        (None, Layer::StartConfig(true), false),
    ];
    for (i, (file, layer, resume)) in runs.into_iter().enumerate() {
        let run = f0_one(case, i + 1, name, file, layer, resume);
        case.point(judge_f0_run(name, &run));
    }
}

fn judge_f0_entry(names: &[String], pages: usize, err: Option<Value>) -> Point {
    Point::new("the feature's entry in the list").part("the list's error", Seen::eq(Some(err), None)).part("the entry", Seen::is(Some(names.iter().any(|n| n == "default_mode_request_user_input")), format!("{} names on {pages} pages", names.len())))
}

// ---- the runner -------------------------------------------------------------------------

type Test = fn(&Case);

fn cases() -> Vec<(&'static str, Test)> {
    vec![
        ("m1_handshake_start_resume", m1_handshake_start_resume),
        ("m2_turn_naming_and_join", m2_turn_naming_and_join),
        ("m3_streamed_items", m3_streamed_items),
        ("m4_environment_in_the_replies", m4_environment_in_the_replies),
        ("m5_codex_thread_id", m5_codex_thread_id),
        ("m6_process_id", m6_process_id),
        ("m7_marker_on_an_mcp_server", m7_marker_on_an_mcp_server),
        ("m8_error_replies", m8_error_replies),
        ("m9_two_approvals_at_once", m9_two_approvals_at_once),
        ("m10_what_the_model_is_given", m10_what_the_model_is_given),
        ("m12_usage_limit", m12_usage_limit),
        ("m13_command_approval_answered", m13_command_approval_answered),
        ("m14_file_approval_answered", m14_file_approval_answered),
        ("m15_permissions_approval_answered", m15_permissions_approval_answered),
        ("m16_amend_network", m16_amend_network),
        ("m17_unanswered_approvals", m17_unanswered_approvals),
        ("m18_answer_and_interrupt", m18_answer_and_interrupt),
        ("m19_tool_environment", m19_tool_environment),
        ("m20_retry_action", m20_retry_action),
        ("m21_review_timeout", m21_review_timeout),
        ("m22_a_message_into_a_running_turn", m22_a_message_into_a_running_turn),
        ("m23_a_resume_with_another_model", m23_a_resume_with_another_model),
        ("m24_the_guide_after_a_resume_and_a_compaction", m24_the_guide_after_a_resume_and_a_compaction),
        ("m25_a_command_past_its_turn", m25_a_command_past_its_turn),
        ("m26_a_sub_agent_beside_our_turn", m26_a_sub_agent_beside_our_turn),
        ("compaction_at_the_automatic_limit", compaction_at_the_automatic_limit),
        ("q0_question_without_the_feature", q0_question_without_the_feature),
        ("q1_question_with_the_feature", q1_question_with_the_feature),
        ("q2_question_unanswered", q2_question_unanswered),
        ("q3_question_answered", q3_question_answered),
        ("q4_question_answered_late", q4_question_answered_late),
        ("f0_question_feature_readable", f0_question_feature_readable),
        // The product's own (sidecar.md 14.1.3, commit 5): the adapter and the core on the binary.
        ("t1_start_and_resume", codex::product::t1_start_and_resume),
        ("t1_refused_start", codex::product::t1_refused_start),
        ("t2_prompt_confirmed_at_the_first", codex::product::t2_prompt_confirmed_at_the_first),
        ("t7_usage_limit", codex::product::t7_usage_limit),
        ("t13_a_message_asked_for_into_the_turn", codex::product::t13_a_message_asked_for_into_the_turn),
        ("t14_the_sentence_after_a_compaction", codex::product::t14_the_sentence_after_a_compaction),
        ("t8_guide_before_a_prompt", codex::product::t8_guide_before_a_prompt),
        ("t9_items_as_rows", codex::product::t9_items_as_rows),
        // The product's requests (14.1.3, commit 6).
        ("a2_each_option_answered", codex::asks::a2_each_option_answered),
        ("a5_an_answer_and_a_stop", codex::asks::a5_an_answer_and_a_stop),
        ("a8_two_open_answered_in_reverse", codex::asks::a8_two_open_answered_in_reverse),
        ("a11_the_file_request_names_its_item", codex::asks::a11_the_file_request_names_its_item),
        ("q5_q6_a_question", codex::asks::q5_q6_a_question),
        ("r2_refused_on_the_binary", codex::asks::r2_refused_on_the_binary),
        // auto's denial (14.1.3, commit 7).
        ("d1_d2_a_denial_answered", codex::asks::d1_d2_a_denial_answered),
        ("d5_a_review_that_timed_out", codex::asks::d5_a_review_that_timed_out),
        ("d6_each_built_retry_on_the_binary", d6_each_built_retry_on_the_binary),
        // The whole sidecar (14.1.3, commit 7).
        ("x1_a_message_on_the_whole_sidecar", codex::whole::x1_a_message_on_the_whole_sidecar),
        ("x2_a_stop_and_a_close_mid_turn", codex::whole::x2_a_stop_and_a_close_mid_turn),
        ("x3_a_killed_sidecar_resumed", codex::whole::x3_a_killed_sidecar_resumed),
        ("x4_a_card_nobody_answers", codex::whole::x4_a_card_nobody_answers),
        ("x5_an_answer_given_twice", codex::whole::x5_an_answer_given_twice),
        ("x6_cannot_be_used_end_to_end", codex::whole::x6_cannot_be_used_end_to_end),
        // Last: it reports the largest frame of the run.
        ("m11_largest_frame", m11_largest_frame),
    ]
}

/// A kept dump names neither this machine nor its owner and holds nothing like a key: the
/// scan finds what is planted (this machine's host in upper case, a home path, a made-up key),
/// and a dump written by the one path every dump takes, of frames that hold all of this
/// machine's names, holds none of them and is written. Needs no binary.
fn a_kept_dump_names_no_machine() -> Result<(), String> {
    let names = codex::machine_names();
    let host = names.iter().find(|n| n.1 == "<host>").map(|n| n.0.clone()).ok_or("no host name read")?;
    let planted = format!("a {} b\nc /Users/someone/x d\ne sk-{} f\n", host.to_uppercase(), "x".repeat(24));
    let seen = codex::private(&planted);
    if seen.len() < 3 {
        return Err(format!("the scan does not see what was planted: {seen:?}"));
    }
    let rec = codex::Rec::new();
    for (name, _, _) in &names {
        rec.line("in", &format!("{{\"serverName\":\"{}.local\",\"at\":\"{}\"}}", name.to_uppercase(), name));
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = rec.dump(dir.path(), "planted")?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if !codex::private(&text).is_empty() || !text.contains("<host>") {
        return Err(format!("the dump holds a name: {:?}", codex::private(&text)));
    }
    // And the scan stops a dump that would hold one.
    let raw = codex::Rec::new();
    raw.line("in", &format!("{{\"token\":\"sk-{}\"}}", "y".repeat(24)));
    if raw.dump(dir.path(), "refused").is_ok() {
        return Err("a dump holding a key was written".into());
    }
    Ok(())
}

/// A case whose findings differ from its version's list fails: a verdict changed, a point
/// missing, a point not expected; and the same findings pass. Needs no binary.
fn a_difference_fails_a_case() -> Result<(), String> {
    use codex::expected::compare;
    let want = [("a", Verdict::Found), ("b", Verdict::NotTriggered)];
    let f = |v: &[(&str, Verdict)]| v.iter().map(|(p, v)| (p.to_string(), *v, String::new())).collect::<Vec<_>>();
    let same = compare(&want, &f(&want));
    let changed = compare(&want, &f(&[("a", Verdict::NotFound), ("b", Verdict::NotTriggered)]));
    let missing = compare(&want, &f(&[("a", Verdict::Found)]));
    let extra = compare(&want, &f(&[("a", Verdict::Found), ("b", Verdict::NotTriggered), ("c", Verdict::Unknown)]));
    if same.is_empty() && changed.len() == 1 && missing.len() == 1 && extra.len() == 1 {
        Ok(())
    } else {
        Err(format!("same {same:?}, changed {changed:?}, missing {missing:?}, extra {extra:?}"))
    }
}

// ---- D6 ---------------------------------------------------------------------------------

/// Each action of the 0.174.0 schema's `GuardianApprovalReviewAction` (seven), as a denial's
/// notice carries it (camelCase), in the run's working directory `cwd`.
fn d6_actions(cwd: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("command", json!({"type": "command", "source": "unifiedExec", "command": "/bin/echo d6", "cwd": cwd})),
        ("execve", json!({"type": "execve", "source": "shell", "program": "/bin/echo", "argv": ["/bin/echo", "d6"], "cwd": cwd})),
        ("writeStdin", json!({"type": "writeStdin", "approvalId": "approval-d6", "processId": "1", "stdin": "d6\n", "cwd": cwd})),
        ("applyPatch", json!({"type": "applyPatch", "cwd": cwd, "files": [format!("{cwd}/d6.txt")]})),
        ("networkAccess", json!({"type": "networkAccess", "target": "https://example.com", "host": "example.com", "protocol": "https", "port": 443})),
        ("mcpToolCall", json!({"type": "mcpToolCall", "server": "d6", "toolName": "echo", "connectorId": null, "connectorName": null, "toolTitle": null})),
        ("requestPermissions", json!({"type": "requestPermissions", "reason": "d6", "permissions": {"network": {"enabled": true}}})),
    ]
}

/// D6 (the review of 14.1.3's commit 7). Given: for each action of [`d6_actions`], a denial's notice
/// on a thread the binary started, read by the product's Codex adapter; the call its one
/// option holds, `thread/approveGuardianDeniedAction`, written to the binary. No model is
/// asked: `thread/start` and the call. Expected: `{}` for each. 0.174.0: as expected for a
/// command, an execve, a patch, a network access and an MCP tool call once the action's
/// `type` is in snake_case; refused for `writeStdin` ("invalid URI: relative URL without a
/// base": its `cwd` is a `PathUri` in Codex's source, the notice's a path; not measured
/// further).
fn d6_each_built_retry_on_the_binary(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "auto_review", json!({})));
    let launch = workriver_sidecar::testing::launch(1, &case.binary, "ws://127.0.0.1:9", &r.home.work);
    let mut adapter = workriver_sidecar::adapter::make("codex", &launch, &workriver_sidecar::adapter::Environment::new(Vec::new())).unwrap_or_else(|e| point::broken(e));
    for (name, action) in d6_actions(&r.home.work_str()) {
        let notice = nf("item/autoApprovalReview/completed", json!({"threadId": t, "turnId": "turn-d6", "reviewId": format!("review-{name}"), "targetItemId": null, "startedAtMs": 1, "completedAtMs": 2, "decisionSource": "agent",
            "review": {"status": "denied", "riskLevel": "low", "userAuthorization": "low", "rationale": "Scripted refusal."}, "action": action}));
        let mut out = workriver_sidecar::adapter::Out::default();
        let call = adapter.read(notice.to_string().as_bytes(), &mut out).into_iter().find_map(|f| match f {
            workriver_sidecar::adapter::Fact::Request(q) => q.options.first().map(|o| o.payload.clone()),
            _ => None,
        });
        let call = call.unwrap_or_else(|| point::broken(format!("the adapter made no card of the {name} denial")));
        case.rec.note("d6 call", json!({"action": name, "params": call}));
        let reply = r.codex.call("thread/approveGuardianDeniedAction", call);
        case.point(judge_d6(name, &reply));
    }
    r.codex.close();
}

fn judge_d6(action: &str, reply: &Result<Value, Value>) -> Point {
    Point::new(format!("D6 the retry the adapter builds for a denied {action}")).part("accepted {}", Seen::eq(Some(reply.clone()), Ok(json!({}))))
}

fn counter_d6() -> Vec<Counter> {
    let ok: Result<Value, Value> = Ok(json!({}));
    let err: Result<Value, Value> = Err(json!({"code": -32600, "message": "invalid Guardian denial event: unknown variant `applyPatch`"}));
    d6_actions("/w")
        .into_iter()
        .map(|(a, _)| {
            let name = judge_d6(a, &ok).name;
            let (measured, otherwise) = if a == "writeStdin" { (&err, &ok) } else { (&ok, &err) };
            let changed = judge_d6(a, otherwise).verdict();
            row("d6", name, if a == "writeStdin" { "accepted" } else { "refused" }, judge_d6(a, measured).verdict(), changed, changed)
        })
        .collect()
}

/// Every counter-frame of every case: frames, fed to the case's own judge, as Codex sent
/// them and in which the behaviour is otherwise.
fn counters() -> Vec<Counter> {
    [
        counter_m1(), counter_m2(), counter_m3(), counter_m4(), counter_m5(), counter_m6(), counter_m7(), counter_m8(), counter_m9(), counter_m10(), counter_m11(), counter_m12(),
        counter_answered(), counter_m16(), counter_m17(), counter_m18(), counter_m19(), counter_m20(), counter_m21(), counter_m22(), counter_m23(), counter_m24(), counter_m25(), counter_m26(), counter_compaction(), counter_d6(),
        counter_q0(), counter_q1(), counter_q2(), counter_q3(), counter_q4(), counter_f0(),
        codex::product::counters(),
        codex::asks::counters(),
        codex::whole::counters(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Every point can fail, across the measured lists: each point
/// marked checked has rows; each row's frames as measured give the list's verdict through the
/// case's own judge, and its frames otherwise give the other verdict it states (or, for frames
/// the judge must not read, the same one; every checked point has at least one row that
/// changes it). A point with no rows is marked baseline only in the list, and no row names a
/// point the list does not have. Frames a judge must refuse fail it (`must_fail`).
fn every_case_can_fail() -> Result<(), String> {
    use codex::expected::{Kind, VERSIONS};
    let rows = counters();
    let list = VERSIONS.iter().flat_map(|(_, groups)| groups.iter().copied().flatten());
    let short = |c: &str| c.split('_').next().unwrap_or("").to_string();
    let mut bad = Vec::new();
    for (case, point, verdict, kind) in list.clone() {
        let mine: Vec<&Counter> = rows.iter().filter(|r| r.case == short(case) && r.point == *point).collect();
        match kind {
            Kind::Baseline if !mine.is_empty() => bad.push(format!("{case} / {point}: marked baseline only, yet it has counter-frames")),
            Kind::Baseline => {}
            Kind::Checked if !mine.iter().any(|r| !r.unread) => bad.push(format!("{case} / {point}: no counter-frames that change it, and not marked baseline only")),
            Kind::Checked => {
                for r in mine {
                    if r.as_measured != *verdict {
                        bad.push(format!("{case} / {point}: as measured the judge gives {}, the list says {}", r.as_measured.word(), verdict.word()));
                    }
                    if !r.unread && r.becomes == *verdict {
                        bad.push(format!("{case} / {point}: {}: the other verdict stated is the list's own", r.otherwise));
                    }
                    if r.changed != r.becomes {
                        bad.push(format!("{case} / {point}: {}: gives {}, not {}", r.otherwise, r.changed.word(), r.becomes.word()));
                    }
                }
            }
        }
    }
    for r in &rows {
        if !list.clone().any(|(c, p, ..)| short(c) == r.case && *p == r.point) {
            bad.push(format!("{} / {}: a row for a point the list does not have", r.case, r.point));
        }
    }
    // Quiet while they run: each panic is the expected outcome, not a message for the output.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let refused: Vec<(&str, bool)> = must_fail().into_iter().map(|(what, judge)| (what, std::panic::catch_unwind(std::panic::AssertUnwindSafe(judge)).is_err())).collect();
    std::panic::set_hook(hook);
    for (what, failed) in refused {
        if !failed {
            bad.push(format!("{what}: judged instead of failing the case"));
        }
    }
    if bad.is_empty() { Ok(()) } else { Err(bad.join("\n")) }
}

/// The tests that need no binary: not ignored, run in every mode.
fn plain() -> Vec<(&'static str, fn() -> Result<(), String>)> {
    vec![("a_kept_dump_names_no_machine", a_kept_dump_names_no_machine), ("a_difference_fails_a_case", a_difference_fails_a_case), ("every_case_can_fail", every_case_can_fail)]
}

thread_local! {
    /// Whether this thread runs a case: its panic is printed with its findings.
    static IN_CASE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--timestamp-tee") {
        codex::whole::timestamp_tee(Path::new(&args[2])).unwrap();
        return;
    }
    if args.get(1).map(String::as_str) == Some("--mcp-server") {
        std::process::exit(codex::mcp::serve(Path::new(&args[2])));
    }
    // The sidecar, for the whole sidecar's cases (`codex/whole.rs`).
    if args.get(1).map(String::as_str) == Some("--host") {
        std::process::exit(workriver_sidecar::testing::program::host(Path::new(&args[2]), workriver_sidecar::testing::program::lock_fd(&args)));
    }
    if args.get(1).map(String::as_str) == Some("--witness") {
        std::process::exit(witness_role(&args[2], &args[3]));
    }
    let ignored = args.iter().any(|a| a == "--ignored" || a == "--include-ignored");
    let named = workriver_sidecar::testing::chosen(&args[1..]);
    let chosen: Vec<(&str, Test)> = cases().into_iter().filter(|(n, _)| named(n)).collect();
    let plain: Vec<_> = plain().into_iter().filter(|(n, _)| named(n)).collect();
    let run_plain = || -> Vec<&'static str> {
        let mut failed = Vec::new();
        for (n, t) in &plain {
            match t() {
                Ok(()) => println!("test {n} ... ok"),
                Err(e) => {
                    println!("test {n} ... FAILED\n{e}");
                    failed.push(*n);
                }
            }
        }
        failed
    };
    if !ignored {
        for (n, _) in &chosen {
            println!("test {n} ... ignored");
        }
        let failed = run_plain();
        let ok = failed.is_empty();
        println!("\ntest result: {}. {} passed; {} failed; {} ignored", if ok { "ok" } else { "FAILED" }, plain.len() - failed.len(), failed.len(), chosen.len());
        if !ok {
            std::process::exit(101);
        }
        return;
    }
    // Verify (the default, what a runner uses) compares with the version's list and fails on a
    // version with none; collect (`--collect`) reports and prints the list, and ends as
    // collected, never ok.
    let collect = args.iter().any(|a| a == "--collect");
    let jobs: usize = match std::env::var("CODEX_MEASURE_JOBS") {
        Err(_) => 3,
        Ok(j) => match j.parse() {
            Ok(n) if n > 0 => n,
            _ => {
                println!("CODEX_MEASURE_JOBS={j:?}: a number of at least 1");
                std::process::exit(101);
            }
        },
    };
    if chosen.is_empty() {
        println!("no case selected by {:?}", &args[1..]);
        std::process::exit(101);
    }
    let selected = chosen.len();
    // A panic's message goes out only scrubbed and scanned, from here on (the version's probe
    // included): a case's with its findings, any other at once.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        if !IN_CASE.get() {
            eprintln!("{}", codex::Rec::new().out(format!("{info}\n")));
        }
    }));
    let m = codex::measured();
    let known = codex::expected::VERSIONS.iter().any(|(v, _)| *v == m.version);
    let header = Case::new("run");
    println!("{}", header.rec.out(format!("codex {} ({}); {}", m.version, m.binary.display(), if collect { "collect: findings reported, not compared" } else if known { "verify: compared with its expectations" } else { "verify: no expectations for this version: every case fails" })));
    // M11 reports the largest frame of the run: it runs after all the others.
    let (last, rest): (Vec<_>, Vec<_>) = chosen.into_iter().partition(|(n, _)| n.starts_with("m11"));
    let failed = std::sync::Mutex::new(Vec::new());
    let executed = std::sync::atomic::AtomicUsize::new(0);
    let listed = std::sync::Mutex::new(Vec::new());
    let started = Instant::now();
    for (batch, width) in [(rest, jobs), (last, 1)] {
        let queue = std::sync::Mutex::new(batch.into_iter());
        std::thread::scope(|s| {
            for _ in 0..width {
                s.spawn(|| {
                    loop {
                        let Some((name, test)) = queue.lock().unwrap().next() else { return };
                        let t0 = Instant::now();
                        let case = Case::new(name);
                        IN_CASE.set(true);
                        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&case)));
                        IN_CASE.set(false);
                        executed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let panicked = res.as_ref().err().map(|p| p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default());
                        let differs = match (collect, codex::expected::expected(&case.version, name)) {
                            (true, _) => Vec::new(),
                            (false, Some(e)) => codex::expected::compare(&e, &case.findings()),
                            (false, None) => vec![format!("no expectations for codex {}", case.version)],
                        };
                        let ok = panicked.is_none() && differs.is_empty();
                        let mut text: String = panicked.iter().map(|p| format!("  failed: {p}\n")).collect();
                        text.extend(differs.iter().map(|d| format!("  differs: {d}\n")));
                        let text = case.rec.out(text) + &case.finish(!ok);
                        println!("test {name} ... {} ({:.1}s)\n{text}", if !ok { "FAILED" } else if collect { "collected" } else { "ok" }, t0.elapsed().as_secs_f64());
                        if collect && panicked.is_none() {
                            listed.lock().unwrap().extend(case.findings().into_iter().map(|(p, v, _)| (name, p, v)));
                        }
                        if !ok {
                            failed.lock().unwrap().push(name);
                        }
                    }
                });
            }
        });
    }
    std::panic::set_hook(hook);
    let executed = executed.into_inner();
    if executed != selected {
        println!("{executed} cases executed of {selected} selected");
        failed.lock().unwrap().push("(cases not executed)");
    }
    if collect {
        let mut listed = listed.into_inner().unwrap();
        let order: Vec<&str> = cases().iter().map(|c| c.0).collect();
        listed.sort_by_key(|(c, _, _)| order.iter().position(|o| o == c));
        let lines: String = listed.iter().map(|(c, p, v)| format!("    ({c:?}, {p:?}, {v:?}),\n")).collect();
        println!("{}", header.rec.out(format!("codex {}: {} points\n{lines}", m.version, listed.len())));
    }
    let mut failed = failed.into_inner().unwrap();
    failed.extend(run_plain());
    println!("\ntest result: {}. {executed} of {selected} executed, {} failed {:?}; {:.0}s", if !failed.is_empty() { "FAILED" } else if collect { "collected" } else { "ok" }, failed.len(), failed, started.elapsed().as_secs_f64());
    if !failed.is_empty() {
        std::process::exit(101);
    }
    if collect {
        // Collected is not verified.
        std::process::exit(2);
    }
}

