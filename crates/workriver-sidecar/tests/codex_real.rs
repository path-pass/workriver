//! The real Codex, measured (sidecar.md 14.1.3, commit 4: "Measure first; no adapter"). The
//! cases are the record: each says what Codex is given and what behaviour is expected, and
//! runs against whatever version is installed.
//!
//! Each case drives `codex app-server` with the tests' JSON-RPC client (`codex/client.rs`)
//! against a scripted Responses stream on 127.0.0.1 (`codex/stream.rs`), in a temporary
//! `HOME` and `CODEX_HOME` (`codex/home.rs`): no model, no network, no account, nothing of the
//! user's own Codex directory read. It states findings (found, not found, not triggered,
//! unknown at the window's end), and the run compares them with what the version is known to
//! do (`codex/expected.rs`, one list per version; a version with no list is reported, not
//! compared). Each case's doc says: given, expected (what the design file assumes), and what
//! 0.174.0 does.
//!
//! The binary is `CODEX_BIN` (a path or a name on `PATH`), else `codex` on `PATH`; its version
//! is read from the handshake. The cases are ignored, as libtest's `#[ignore]`: `cargo test
//! --workspace` lists them and runs none. Run them with `cargo test -p workriver-sidecar --test
//! codex_real -- --ignored [part of a name]` (`CODEX_MEASURE_JOBS`, default 3, at once).
//!
//! The frames stay in memory for the assertions; nothing is written to the repository. When a
//! case fails, or with `CODEX_MEASURE_KEEP=<dir>`, its frames are written there (else to one
//! temporary directory of the run), scrubbed of this machine's paths and names, and the path is
//! printed: for debugging only. `a_kept_dump_names_no_machine`, not ignored, guards what a
//! dump may hold. This binary has a main of its own because it is also the stdio MCP server
//! Codex starts (`--mcp-server <report>`).

mod codex;

use std::path::Path;
use std::time::{Duration, Instant};

use codex::client::{Codex, thread_params, turn_params};
use codex::home::Home;
use codex::stream::{self, Call, Reply, Script, Stream};
use codex::{Case, STEP, Verdict, WINDOW};
use serde_json::{Value, json};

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

/// M1. Given: the handshake with and without `experimentalApi`; `thread/start`, then
/// `thread/resume` with `excludeTurns`, in the modes `user` and `auto_review`; a command the
/// sandbox sends for approval. Expected (5.1): a start and a resume give the thread and its
/// model, `excludeTurns` no turns, and `availableDecisions` only with `experimentalApi`.
/// 0.174.0: `userAgent` is `<client>/0.174.0 (...)`; start and resume as expected in both modes;
/// `availableDecisions` comes without `experimentalApi` too, and offers `accept`,
/// `acceptWithExecpolicyAmendment` and `cancel` (no `decline`, no `acceptForSession`).
fn m1_handshake_start_resume(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let ua = r.codex.frames().iter().find_map(|f| f.pointer("/result/userAgent").cloned());
    case.finding("handshake userAgent", if ua.is_some() { Verdict::Found } else { Verdict::NotFound }, format!("{ua:?}"));
    let mut threads = Vec::new();
    for reviewer in ["user", "auto_review"] {
        let res = r.codex.call("thread/start", thread_params(&r.home, reviewer, json!({}))).expect("thread/start");
        let id = str_at(&res, "/thread/id").to_string();
        case.finding(
            &format!("thread/start ({reviewer})"),
            if !id.is_empty() && res.get("model").is_some() { Verdict::Found } else { Verdict::NotFound },
            format!("thread {id}, model {}, approvalPolicy {}, approvalsReviewer {}, sandbox {}", res["model"], res["approvalPolicy"], res["approvalsReviewer"], res["sandbox"]),
        );
        // One turn, so that a resume has turns it could give back.
        let m = r.codex.mark();
        turn(&mut r.codex, &id, "hello", &format!("act-m1-{reviewer}"));
        r.codex.turn_end(m, None, STEP).expect("the turn ends");
        threads.push((reviewer, id));
    }
    r.codex.close();
    let mut c = start(case, &r.home, true, &[]);
    for (reviewer, id) in &threads {
        let res = c.call("thread/resume", thread_params(&r.home, reviewer, json!({"threadId": id, "excludeTurns": true}))).expect("thread/resume");
        let turns = res.pointer("/thread/turns").cloned();
        let same = str_at(&res, "/thread/id") == id;
        let none = turns.as_ref().and_then(Value::as_array).is_none_or(|t| t.is_empty());
        case.finding(
            &format!("thread/resume excludeTurns ({reviewer})"),
            if same && none && res.get("model").is_some() { Verdict::Found } else { Verdict::NotFound },
            format!("same thread {same}, turns {turns:?}, model {}, approvalsReviewer {}", res["model"], res["approvalsReviewer"]),
        );
    }
    c.close();
    // availableDecisions, with experimentalApi and without.
    for experimental in [true, false] {
        let mut r = run_with(case, once(vec![stream::escalated("call_m1", "/bin/echo m1")]), Config::default(), experimental, &[]);
        let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
        let m = r.codex.mark();
        turn(&mut r.codex, &t, "run it", "act-m1-ad");
        match r.codex.method(m, "item/commandExecution/requestApproval", STEP) {
            Some((_, f)) => {
                let ad = f.pointer("/params/availableDecisions").cloned();
                case.finding(
                    &format!("availableDecisions, experimentalApi {experimental}"),
                    if ad.is_some() { Verdict::Found } else { Verdict::NotFound },
                    format!("{ad:?}"),
                );
                r.codex.answer(&f["id"], json!({"decision": "decline"}));
                r.codex.turn_end(m, None, STEP);
            }
            None => case.finding(&format!("availableDecisions, experimentalApi {experimental}"), Verdict::NotTriggered, "no command approval came"),
        }
        r.codex.close();
    }
}

// ---- more of what the cases share --------------------------------------------------------

/// The serverRequest/resolved of request `id`, from `from` on.
fn resolved(c: &Codex, from: usize, id: &Value, limit: Duration) -> Option<(usize, Value)> {
    c.wait(from, limit, |f| method(f) == "serverRequest/resolved" && f.pointer("/params/requestId") == Some(id))
}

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

/// What followed `from`, up to the turn's end and one window after it: the frames' outline,
/// where the request's `resolved` came (by its place in the outline) and how the turn ended.
fn after(c: &Codex, from: usize, req: &Value, turn: &str) -> String {
    let end = c.turn_end(from, Some(turn), STEP);
    std::thread::sleep(WINDOW);
    let res = resolved(c, from, req, Duration::ZERO);
    format!(
        "frames after the answer: {:?}; resolved at {}; turn end {}",
        outline(c, from),
        res.map(|(i, _)| format!("frame {}", i - from)).unwrap_or_else(|| format!("unknown: not seen in {WINDOW:?} after the end")),
        end.map(|(_, f)| str_at(&f, "/params/turn/status").to_string()).unwrap_or_else(|| format!("unknown: not seen in {STEP:?}")),
    )
}

/// A file of the run's working directory, once it exists and is whole (written by rename).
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
        env.insert(n.into(), std::env::var(n).map(Value::String).unwrap_or(Value::Null));
    }
    // SAFETY: plain reads of this process's own ids.
    let (pid, ppid, pgid, sid) = unsafe { (libc::getpid(), libc::getppid(), libc::getpgid(0), libc::getsid(0)) };
    let v = json!({"pid": pid, "ppid": ppid, "pgid": pgid, "sid": sid, "env": env});
    std::fs::write(format!("{file}.tmp"), v.to_string()).unwrap();
    std::fs::rename(format!("{file}.tmp"), file).unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    while !Path::new(gate).exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    0
}

/// The system's read of one process: its row and the variables `names`.
fn system_read(pid: u32, names: &[&str]) -> Value {
    use workriver_sidecar::process::table::{System, Table};
    let row = System.row(pid).ok().flatten();
    let env = System.env(pid, names);
    json!({"pid": pid, "row": row.map(|r| json!({"parent": r.parent, "group": r.group, "session": r.session, "name": r.name})), "env": format!("{env:?}")})
}

/// Whether `pid` is under `root` by the system's table (its parent chain reaches it).
fn under(pid: u32, root: u32) -> bool {
    use workriver_sidecar::process::table::{System, Table};
    let mut p = pid;
    for _ in 0..64 {
        if p == root {
            return true;
        }
        match System.row(p).ok().flatten() {
            Some(r) if r.parent != 0 && r.parent != p => p = r.parent,
            _ => return false,
        }
    }
    false
}

fn verdict(b: bool) -> Verdict {
    if b { Verdict::Found } else { Verdict::NotFound }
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
    let mut orders = std::collections::BTreeMap::<String, usize>::new();
    let mut times = Vec::new();
    for k in 0..20 {
        let m = r.codex.mark();
        let action = format!("act-m2-{k}");
        let t0 = Instant::now();
        let id = r.codex.send("turn/start", turn_params(&t, "hello", &action));
        let e = echo(&r.codex, m, &action, STEP).expect("the echo");
        times.push(t0.elapsed().as_millis() as u64);
        r.codex.turn_end(m, None, STEP).expect("the turn ends");
        let fs = r.codex.frames();
        let mut firsts: Vec<(usize, &str)> = Vec::new();
        for (i, f) in fs.iter().enumerate().skip(m) {
            if f.get("id") == Some(&json!(id)) && f.get("method").is_none() {
                firsts.push((i, "reply"));
            } else if method(f) == "turn/started" {
                firsts.push((i, "turn/started"));
            } else if i == e.0 {
                firsts.push((i, "echo"));
            }
        }
        firsts.sort();
        firsts.dedup_by_key(|x| x.1);
        let order: Vec<&str> = firsts.iter().map(|x| x.1).collect();
        *orders.entry(order.join(" < ")).or_default() += 1;
    }
    case.finding("which frame names a turn first, 20 turns", Verdict::Found, format!("orders seen (order: times): {orders:?}"));
    case.finding("write to echo, ms, 20 turns (scripted stream)", Verdict::Found, format!("{times:?}"));
    // The join.
    let gate = stream::Gate::new();
    q.push(stream::held("resp_held", gate.clone(), vec![stream::message("msg_held", "held")]));
    let m = r.codex.mark();
    let a = turn(&mut r.codex, &t, "first", "act-m2-a");
    assert!(gate.wait_held(STEP), "the turn's request reaches the stream");
    let b = r.codex.call("turn/start", turn_params(&t, "second", "act-m2-b"));
    let joined = str_at(b.as_ref().unwrap_or(&Value::Null), "/turn/id").to_string();
    gate.release();
    r.codex.turn_end(m, Some(&a), STEP).expect("the running turn ends");
    std::thread::sleep(Duration::from_secs(2));
    let starts = r.codex.frames()[m..].iter().filter(|f| method(f) == "turn/started").count();
    case.finding("a turn/start into a running turn: its reply names the running turn", verdict(joined == a), format!("running {a}, reply {b:?}; turn/started frames since: {starts}; outline {:?}", outline(&r.codex, m)));
    r.codex.close();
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
    compare(case, &mut r, &t, "agent message", &["item/agentMessage/delta"], |i| i["text"].as_str().unwrap_or("").to_string());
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
    compare(case, &mut r, &t, "reasoning summary", &["item/reasoning/summaryTextDelta"], |i| i["summary"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<String>()).unwrap_or_default());
    // The same turn's frames, read for the reasoning's own text.
    let fs = r.codex.frames();
    let raw: String = fs.iter().filter(|f| method(f) == "item/reasoning/textDelta").filter_map(|f| f.pointer("/params/delta").and_then(Value::as_str)).collect();
    let item = fs.iter().rev().find(|f| method(f) == "item/completed" && str_at(f, "/params/item/type") == "reasoning").cloned().unwrap_or(Value::Null);
    let content: String = item.pointer("/params/item/content").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    case.finding("reasoning text: completed item holds its deltas byte for byte", if raw.is_empty() { Verdict::NotTriggered } else { verdict(raw == content) }, format!("deltas {raw:?}; item content {content:?}"));
    // A command's output, in the sandbox.
    q.call(stream::command("call_out", "for i in 1 2 3; do echo \"line $i ✓\"; sleep 0.2; done; printf 'end'"));
    compare(case, &mut r, &t, "command output", &["item/commandExecution/outputDelta"], |i| i["aggregatedOutput"].as_str().unwrap_or("").to_string());
    // A file change's output: a patch the sandbox lets through.
    q.call(stream::add_file("call_patch", "streamed.txt"));
    compare(case, &mut r, &t, "file change output", &["item/fileChange/outputDelta"], |i| i.to_string());
    // A plan: a proposed plan in plan mode.
    let plan = "<proposed_plan>\n# Plan\n- one ✓\n- two\n</proposed_plan>";
    let mut steps = vec![stream::created("resp_plan"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "role": "assistant", "id": "msg_plan", "status": "in_progress", "content": []}}))];
    for chunk in plan.as_bytes().chunks(9) {
        steps.push(ev(json!({"type": "response.output_text.delta", "item_id": "msg_plan", "output_index": 0, "content_index": 0, "delta": String::from_utf8_lossy(chunk)})));
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": stream::message("msg_plan", plan)})));
    steps.push(stream::completed("resp_plan"));
    q.push(Reply::Sse(steps));
    let m = r.codex.mark();
    let mut p = turn_params(&t, "plan it", "act-plan");
    p["collaborationMode"] = json!({"mode": "plan", "settings": {"model": "gpt-6.2-sol", "reasoning_effort": null, "developer_instructions": null}});
    match r.codex.call("turn/start", p) {
        Ok(_) => {
            r.codex.turn_end(m, None, STEP);
            let fs = r.codex.frames();
            let deltas: String = fs[m..].iter().filter(|f| method(f) == "item/plan/delta").filter_map(|f| f.pointer("/params/delta").and_then(Value::as_str)).collect();
            let item = fs[m..].iter().find(|f| method(f) == "item/completed" && str_at(f, "/params/item/type") == "plan").cloned();
            let text = item.as_ref().map(|i| str_at(i, "/params/item/text").to_string()).unwrap_or_default();
            case.finding("plan: completed item holds its deltas byte for byte", if deltas.is_empty() || item.is_none() { Verdict::NotTriggered } else { verdict(deltas == text) }, format!("deltas {deltas:?}; item {text:?}; outline {:?}", outline(&r.codex, m)));
        }
        Err(e) => case.finding("plan: completed item holds its deltas byte for byte", Verdict::NotTriggered, format!("turn/start in plan mode refused: {e}")),
    }
    r.codex.close();
}

/// One turn; the deltas of `delta_methods` joined, against `of(completed item)` of the
/// item the deltas name.
fn compare(case: &Case, r: &mut Run, t: &str, kind: &str, delta_methods: &[&str], of: impl Fn(&Value) -> String) {
    let m = r.codex.mark();
    let id = turn(&mut r.codex, t, kind, &format!("act-{}", kind.replace(' ', "-")));
    r.codex.turn_end(m, Some(&id), STEP).expect("the turn ends");
    let fs = r.codex.frames();
    let deltas: Vec<&Value> = fs[m..].iter().filter(|f| delta_methods.contains(&method(f))).collect();
    if deltas.is_empty() {
        case.finding(&format!("{kind}: completed item holds its deltas byte for byte"), Verdict::NotTriggered, format!("no {delta_methods:?}; outline {:?}", outline(&r.codex, m)));
        return;
    }
    let item_id = str_at(deltas[0], "/params/itemId").to_string();
    let joined: String = deltas.iter().filter_map(|f| f.pointer("/params/delta").and_then(Value::as_str)).collect();
    let item = item_completed(&r.codex, m, &item_id, Duration::ZERO).map(|(_, f)| f["params"]["item"].clone()).unwrap_or(Value::Null);
    let text = of(&item);
    // Every delta's bytes in the completed item, in their order (the premise of decision 99);
    // whether the deltas are all of it is said beside.
    let mut rest = text.as_str();
    let mut held = true;
    for d in deltas.iter().filter_map(|f| f.pointer("/params/delta").and_then(Value::as_str)) {
        match rest.find(d) {
            Some(i) => rest = &rest[i + d.len()..],
            None => held = false,
        }
    }
    case.finding(&format!("{kind}: completed item holds its deltas byte for byte"), verdict(held), format!("{} deltas, joined {joined:?}; completed {text:?}; the deltas are the whole of it: {}", deltas.len(), joined == text));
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
    let id = r.codex.send("thread/start", thread_params(&r.home, "user", cfg.clone()));
    let rep = r.codex.reply_to(id, STEP).expect("thread/start answers").expect("succeeds");
    let t = str_at(&rep, "/thread/id").to_string();
    case.finding("thread/start's reply gives the environment back (the token)", verdict(rep.to_string().contains(TOKEN)), format!("reply keys {:?}", rep.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>())));
    let m = r.codex.mark();
    turn(&mut r.codex, &t, "hello", "act-m4");
    r.codex.turn_end(m, None, STEP);
    r.codex.close();
    let mut c = start(case, &r.home, true, &[]);
    let mut p = thread_params(&r.home, "user", cfg);
    p["threadId"] = json!(t);
    p["excludeTurns"] = json!(true);
    let rep = c.call("thread/resume", p).expect("thread/resume");
    case.finding("thread/resume's reply gives the environment back (the token)", verdict(rep.to_string().contains(TOKEN)), format!("reply keys {:?}", rep.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>())));
    let any = c.frames().iter().chain(std::iter::empty()).any(|f| f.to_string().contains(TOKEN));
    case.finding("the token in any frame of the resumed app-server", verdict(any), "");
    c.close();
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
            r.codex.call("thread/resume", p).expect("resume");
        }
        let file = format!("w{n}.json");
        let gate = format!("g{n}");
        q.call(stream::command(&format!("call_m5_{n}"), &witness_cmd(&file, &gate)));
        let m = r.codex.mark();
        turn(&mut r.codex, &t, "witness", &format!("act-m5-{n}"));
        let w = witness(&r.home, &file, STEP).expect("the witness reports");
        let pid = w["pid"].as_u64().unwrap() as u32;
        let sys = system_read(pid, &["CODEX_THREAD_ID"]);
        case.rec.note("witness", json!({"self": w, "system": sys}));
        std::fs::write(r.home.work.join(&gate), "").unwrap();
        r.codex.turn_end(m, None, STEP);
        let shell = std::fs::read_to_string(r.home.work.join(format!("{file}.shell"))).unwrap_or_default();
        let own = w.pointer("/env/CODEX_THREAD_ID").and_then(Value::as_str).unwrap_or("");
        let sys_s = sys["env"].as_str().unwrap_or("");
        case.finding(
            &format!("CODEX_THREAD_ID equals the session in a tool's process ({label})"),
            verdict(own == t && sys_s.contains(&t)),
            format!("thread {t}; the tool's own read {own:?}; the system's read {sys_s}; the shell's own line {:?}", shell.trim()),
        );
    }
    r.codex.close();
}

// ---- M6 ---------------------------------------------------------------------------------

/// M6. Given: ten commands, five that run at once and five after an approval, each writing
/// its shell's pid; the system's read of the group. Expected (4.3, decision 97): `processId`
/// is the system's id of the command's process, null at `item/started` only while an
/// approval waits. 0.174.0: `processId` names neither the shell nor the command in any run
/// (a small number of its own); for an approved command it is null at `item/started` and in
/// the request, present at `item/completed`.
fn m6_process_id(case: &Case) {
    let q = stream::Queue::new();
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let mut rows = Vec::new();
    let mut all_one = true;
    let mut which = std::collections::BTreeSet::new();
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
        turn(&mut r.codex, &t, "witness", &format!("act-m6-{n}"));
        let mut at_request = Value::Null;
        if approved {
            let (_, req) = r.codex.method(m, "item/commandExecution/requestApproval", STEP).expect("an approval");
            let started = r.codex.frames()[m..].iter().find(|f| method(f) == "item/started" && str_at(f, "/params/item/id") == call_id).map(|f| f.pointer("/params/item/processId").cloned());
            at_request = json!({"request": req["params"].get("processId"), "started_before_answer": started});
            r.codex.answer(&req["id"], json!({"decision": "accept"}));
        }
        let w = witness(&r.home, &file, STEP).expect("the witness reports");
        let shell: u32 = std::fs::read_to_string(r.home.work.join(format!("{file}.shell"))).unwrap_or_default().split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let wpid = w["pid"].as_u64().unwrap() as u32;
        // Read while the command runs: the item's started frame, the system's table.
        let started = r.codex.wait(m, Duration::from_secs(5), |f| method(f) == "item/started" && str_at(f, "/params/item/id") == call_id).map(|(_, f)| f.pointer("/params/item/processId").cloned().unwrap_or(Value::Null));
        let shell_row = system_read(shell, &[]);
        let under_shell = under(shell, r.codex.pid);
        std::fs::write(r.home.work.join(&gate), "").unwrap();
        let done = item_completed(&r.codex, m, &call_id, STEP).map(|(_, f)| f.pointer("/params/item/processId").cloned().unwrap_or(Value::Null));
        r.codex.turn_end(m, None, STEP);
        let pid_of = |v: &Option<Value>| v.as_ref().and_then(|v| v.as_str().and_then(|s| s.parse::<u32>().ok()).or(v.as_u64().map(|x| x as u32)));
        let (ps, pd) = (pid_of(&started), pid_of(&done));
        let names = |p: Option<u32>| match p {
            Some(p) if p == shell => "the shell",
            Some(p) if p == wpid => "the command",
            Some(_) => "neither",
            None => "absent",
        };
        let (a, b) = (names(ps), names(pd));
        which.insert(format!("{a}/{b}"));
        if !(a == b && (a == "the shell" || a == "the command") && under_shell) {
            all_one = false;
        }
        rows.push(json!({"n": n, "approved": approved, "at_approval": at_request, "started": started, "completed": done, "shell": shell, "command": wpid, "names_at_started": a, "names_at_completed": b, "shell_under_app_server": under_shell, "shell_row": shell_row}));
    }
    case.rec.note("m6 rows", json!(rows));
    case.finding("processId is this system's id of one and the same process in every run", verdict(all_one), format!("at started / at completed, per run: {which:?}"));
    for row in &rows {
        case.finding(&format!("processId, run {} ({})", row["n"], if row["approved"].as_bool().unwrap() { "after an approval" } else { "at once" }), Verdict::Found, format!("approval {}, started {}, completed {}, shell {}, command {}", row["at_approval"], row["started"], row["completed"], row["shell"], row["command"]));
    }
    r.codex.close();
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
    let mut c = start(case, &home, true, &env);
    let t = thread_start(&mut c, thread_params(&home, "user", cfg.clone()));
    let m = c.mark();
    turn(&mut c, &t, "hello", "act-m7");
    c.turn_end(m, None, STEP);
    let tools = stream.calls().first().map(|b| stream::Call { n: 0, body: b.clone() }.tools()).unwrap_or_default();
    case.rec.note("tools offered", json!(tools));
    let seen = |label: &str, at: usize| {
        for (name, path, forwarded) in [("witness", &fwd, true), ("control", &ctl, false)] {
            let got = codex::until(STEP, || codex::mcp::reports(path).get(at).cloned());
            let Some(rep) = got else {
                case.finding(&format!("{name} ({label}): started"), Verdict::NotTriggered, "no report from the server");
                continue;
            };
            let pid = rep["pid"].as_u64().unwrap() as u32;
            let sys = system_read(pid, &["WORKRIVER_AGENT"]);
            case.rec.note("mcp server", json!({"server": name, "label": label, "self": rep, "system": sys}));
            let own = rep.pointer("/env/WORKRIVER_AGENT").and_then(Value::as_str);
            let has = own == Some(MARKER) && sys["env"].as_str().unwrap_or("").contains(MARKER);
            case.finding(
                &format!("{name} ({label}, {}): the marker in the server's environment", if forwarded { "forwarded" } else { "not forwarded" }),
                verdict(has),
                format!("its own read {own:?}; the system's read {}", sys["env"]),
            );
        }
    };
    seen("start", 0);
    c.close();
    let mut c = start(case, &home, true, &env);
    let mut p = thread_params(&home, "user", cfg);
    p["threadId"] = json!(t);
    c.call("thread/resume", p).expect("resume");
    let m = c.mark();
    turn(&mut c, &t, "hello again", "act-m7-r");
    c.turn_end(m, None, STEP);
    seen("resume", 1);
    c.close();
}

// ---- M8 ---------------------------------------------------------------------------------

/// The model's call of the MCP server's tool, through the code tool as N2.0 made it.
fn mcp_ask_call() -> Value {
    json!({"type": "custom_tool_call", "id": "ctc_ask", "call_id": "call_ask", "name": "exec", "namespace": "functions", "input": "text(await tools.mcp__witness__ask({}))"})
}

fn question_call(call_id: &str, questions: Value) -> Value {
    stream::function(call_id, "request_user_input", json!({"questions": questions}))
}

fn shade_question() -> Value {
    json!([{"id": "shade", "header": "Shade", "question": "Which shade?", "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}])
}

const QUESTION_ON: &str = "default_mode_request_user_input = true";

/// M8. Given: an error reply to each server request a client can provoke: a question, an MCP
/// form (declined, and an error), a tool the client registered. Expected: each ends as a
/// failure the turn survives. 0.174.0: a question's error gives the model `{"answers":{}}`; an
/// MCP form's error reaches the server as `decline`, as a decline does; a registered tool's
/// error fails its item ("dynamic tool request failed") with no `serverRequest/resolved`; the
/// turn completes each time. The token refresh, the attestation and the two legacy approvals
/// cannot be provoked: not triggered.
fn m8_error_replies(case: &Case) {
    // (label, the call, config, thread extra, the request's method, the reply)
    let reports = tempfile::tempdir().unwrap();
    case.rec.hide(reports.path().canonicalize().unwrap().to_str().unwrap(), "<reports>");
    let mcp = mcp_table("witness", &reports.path().join("r.jsonl"), "default_tools_approval_mode = \"approve\"\ntool_timeout_sec = 20");
    let dynamic = json!({"dynamicTools": [{"type": "function", "name": "measure_count", "description": "Count a sample", "inputSchema": {"type": "object", "properties": {"value": {"type": "integer"}}}}]});
    let runs: Vec<(&str, Value, Config, Value, &str, Option<Value>)> = vec![
        ("a question, an error", question_call("call_q", shade_question()), Config { features: QUESTION_ON, ..Default::default() }, json!({}), "item/tool/requestUserInput", None),
        ("an MCP form, declined", mcp_ask_call(), Config { tables: &mcp, ..Default::default() }, json!({}), "mcpServer/elicitation/request", Some(json!({"action": "decline"}))),
        ("an MCP form, an error", mcp_ask_call(), Config { tables: &mcp, ..Default::default() }, json!({}), "mcpServer/elicitation/request", None),
        ("a tool the client registered, an error", stream::function("call_dyn", "measure_count", json!({"value": 1})), Config::default(), dynamic, "item/tool/call", None),
    ];
    for (label, call, cfg, extra, want, reply) in runs {
        let q = stream::Queue::new();
        q.call(call);
        let (mut r, _t, turn_id, m) = asked(case, &q, cfg, extra);
        let Some((_, req)) = r.codex.request(m, STEP) else {
            case.finding(label, Verdict::NotTriggered, format!("no request came; outline {:?}", outline(&r.codex, m)));
            r.codex.close();
            continue;
        };
        if method(&req) != want {
            case.finding(label, Verdict::NotTriggered, format!("another request came: {}", method(&req)));
            r.codex.answer_error(&req["id"], -32601, "not supported");
            r.codex.close();
            continue;
        }
        let at = r.codex.mark();
        match reply {
            Some(v) => r.codex.answer(&req["id"], v),
            None => r.codex.answer_error(&req["id"], -32601, "not supported"),
        }
        let what = after(&r.codex, at, &req["id"], &turn_id);
        let outputs: Vec<Value> = r.stream.calls().iter().skip(1).flat_map(|b| b["input"].as_array().cloned().unwrap_or_default()).filter(|i| i["type"].as_str().is_some_and(|t| t.ends_with("_output"))).collect();
        case.finding(label, Verdict::Found, format!("{what}; the call's output given to the model: {outputs:?}"));
        r.codex.close();
    }
    for k in ["the token refresh", "the attestation", "the two legacy approvals"] {
        case.finding(k, Verdict::NotTriggered, "a client cannot provoke it");
    }
}

// ---- M9 ---------------------------------------------------------------------------------

/// M9. Given: one model step with two commands that need approval. Expected: both requests
/// arrive before either is answered, and each `serverRequest/resolved` names its own.
/// 0.174.0: as expected.
fn m9_two_approvals_at_once(case: &Case) {
    let q = stream::Queue::new();
    q.push(stream::items("resp_two", vec![stream::escalated("call_a", "/bin/echo a"), stream::escalated("call_b", "/bin/echo b")]));
    let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), json!({}));
    let first = r.codex.request(m, STEP).expect("a request");
    let second = r.codex.request(first.0 + 1, WINDOW);
    case.finding("both arrive before either is answered", if second.is_some() { Verdict::Found } else { Verdict::Unknown }, format!("first {} {}; second {:?}", method(&first.1), first.1["params"]["itemId"], second.as_ref().map(|s| (method(&s.1).to_string(), s.1["params"]["itemId"].clone()))));
    let mut reqs = vec![first.1.clone()];
    reqs.extend(second.map(|s| s.1));
    let at = r.codex.mark();
    for q in &reqs {
        r.codex.answer(&q["id"], json!({"decision": "accept"}));
    }
    let mut later = Vec::new();
    if reqs.len() == 1 {
        // The second came only after the first was answered.
        if let Some((_, s)) = r.codex.request(at, STEP) {
            r.codex.answer(&s["id"], json!({"decision": "accept"}));
            later.push(s);
        }
    }
    reqs.extend(later);
    r.codex.turn_end(at, Some(&turn_id), STEP);
    std::thread::sleep(Duration::from_secs(2));
    let names: Vec<String> = reqs.iter().map(|q| format!("{} -> resolved {}", q["id"], resolved(&r.codex, m, &q["id"], Duration::ZERO).is_some())).collect();
    case.finding("each resolved names its own", verdict(reqs.iter().all(|q| resolved(&r.codex, m, &q["id"], Duration::ZERO).is_some())), format!("{names:?}; outline {:?}", outline(&r.codex, at)));
    r.codex.close();
}

// ---- M10 --------------------------------------------------------------------------------

/// M10. Given: developer instructions at a start and at a resume, and a `turn/start` whose
/// text is a guide and then a delivery, after each; read where the scripted stream receives
/// the request. Expected (5.1): the start's instructions reach the model; the user message is
/// the text, whole, once. 0.174.0: as expected, after a start and after a resume; a resume's
/// developer instructions do not reach the model (the start's stay).
fn m10_what_the_model_is_given(case: &Case) {
    let mut r = run(case, once(vec![]), Config::default());
    let g1 = "MEASURED-GUIDE-START: run workriver brief.";
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({"developerInstructions": g1})));
    let text = "MEASURED-GUIDE-PROMPT: the guide, prepended.\n\nMEASURED-DELIVERY: the delivery's text, whole.";
    let check = |r: &mut Run, label: &str, guides: &[&str]| {
        let n = r.stream.calls().len();
        let m = r.codex.mark();
        turn(&mut r.codex, &t, text, &format!("act-m10-{}", label.replace(' ', "-")));
        r.codex.turn_end(m, None, STEP);
        let calls = r.stream.calls();
        let call = stream::Call { n, body: calls[n].clone() };
        let dev = call.texts("developer");
        let users = call.texts("user");
        for g in guides {
            let k = dev.iter().filter(|d| d.contains(g)).count();
            case.finding(&format!("{label}: a developer message has {:?}", &g[..g.find(':').unwrap()]), verdict(k == 1), format!("{k} developer texts carry it"));
        }
        // The history carries the earlier turns' messages: this turn's is the last, and it is
        // there once more than in the request before it.
        let before = if n == 0 { 0 } else { stream::Call { n: n - 1, body: calls[n - 1].clone() }.texts("user").iter().filter(|u| u.contains("MEASURED-")).count() };
        let parts = users.iter().filter(|u| u.contains("MEASURED-")).count();
        let last = users.last().map(String::as_str) == Some(text);
        case.finding(&format!("{label}: the user message is the text, whole, once"), verdict(last && parts == before + 1), format!("the last user text is it {last}; texts with a marker {parts}, in the request before {before}"));
    };
    check(&mut r, "after a start", &[g1]);
    r.codex.close();
    r.codex = start(case, &r.home, true, &[]);
    let g2 = "MEASURED-GUIDE-RESUME: another guide.";
    let mut p = thread_params(&r.home, "user", json!({"developerInstructions": g2}));
    p["threadId"] = json!(t);
    r.codex.call("thread/resume", p).expect("resume");
    let n = r.stream.calls().len();
    check(&mut r, "after a resume", &[]);
    let call = stream::Call { n, body: r.stream.calls()[n].clone() };
    let dev = call.texts("developer");
    let (old, new) = (dev.iter().any(|d| d.contains("MEASURED-GUIDE-START")), dev.iter().any(|d| d.contains("MEASURED-GUIDE-RESUME")));
    case.finding("after a resume: the resume's developerInstructions reach the model", verdict(new), format!("the start's guide present {old}; the resume's present {new}"));
    r.codex.close();
}

// ---- M12 --------------------------------------------------------------------------------

/// M12. Given: the model's stream answers 429 `usage_limit_reached`; then
/// `account/rateLimits/read` with no account. Expected: the user message's echo before the
/// usage error. 0.174.0: the echo, then an error with `codexErrorInfo` `usageLimitExceeded`,
/// the turn failed; the read is refused ("codex account authentication required to read rate
/// limits").
fn m12_usage_limit(case: &Case) {
    let script: Script = Box::new(|_c: &Call| Reply::Status(429, json!({"error": {"type": "usage_limit_reached", "message": "scripted quota", "resets_at": 1900000000, "plan_type": "plus"}})));
    let mut r = run(case, script, Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
    let m = r.codex.mark();
    let id = turn(&mut r.codex, &t, "hello", "act-m12");
    let end = r.codex.turn_end(m, Some(&id), STEP);
    let fs = r.codex.frames();
    let e = echo(&r.codex, m, "act-m12", Duration::ZERO).map(|x| x.0);
    let err = fs.iter().enumerate().skip(m).find(|(_, f)| method(f) == "error").map(|(i, f)| (i, f.clone()));
    case.finding("the echo before the usage error", verdict(matches!((e, &err), (Some(a), Some((b, _))) if a < *b)), format!("echo at {e:?}, error {err:?}; end {:?}; outline {:?}", end.map(|x| x.1["params"]["turn"]["status"].clone()), outline(&r.codex, m)));
    let read = r.codex.call("account/rateLimits/read", json!({}));
    case.finding("account/rateLimits/read with no account", Verdict::Found, format!("{read:?}"));
    r.codex.close();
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
    let _ = r.codex.call("experimentalFeature/list", json!({"threadId": t}));
    let m = r.codex.mark();
    turn(&mut r.codex, &t, "hello", "act-m11");
    r.codex.turn_end(m, None, STEP);
    r.codex.close();
    let (bytes, what) = codex::LARGEST.lock().unwrap().clone();
    case.finding("the largest frame of the run is within the line reader's bound", verdict(bytes > 0 && bytes <= LINE_BOUND), format!("{bytes} bytes ({what}), over the cases this run made before it and its own; the bound {LINE_BOUND}"));
}

/// The line reader's bound on one frame of the harness (sidecar.md 4.1; the sidecar's
/// `host::harness::LINE`, private to the product).
const LINE_BOUND: usize = 64 * 1024 * 1024;

// ---- M13 to M16 -------------------------------------------------------------------------

/// One run per answer: the request, the answer, then what followed to the turn's end and a
/// window after it.
fn answered(case: &Case, label: &str, call: Value, cfg: Config, extra: Value, want: &str, answer: impl Fn(&Value) -> Option<Value>) -> Option<Value> {
    let q = stream::Queue::new();
    q.call(call);
    let (mut r, _t, turn_id, m) = asked(case, &q, cfg, extra);
    let Some((_, req)) = r.codex.request(m, STEP) else {
        case.finding(label, Verdict::NotTriggered, format!("no request; outline {:?}", outline(&r.codex, m)));
        r.codex.close();
        return None;
    };
    if method(&req) != want {
        case.finding(label, Verdict::NotTriggered, format!("another request: {}", method(&req)));
        r.codex.close();
        return None;
    }
    let Some(a) = answer(&req) else {
        case.finding(label, Verdict::NotTriggered, format!("not offered: {:?}", req["params"].get("availableDecisions")));
        r.codex.close();
        return Some(req);
    };
    let at = r.codex.mark();
    r.codex.answer(&req["id"], a);
    let what = after(&r.codex, at, &req["id"], &turn_id);
    let item_id = str_at(&req, "/params/itemId").to_string();
    let item = item_completed(&r.codex, m, &item_id, Duration::ZERO).map(|(_, f)| f["params"]["item"].clone());
    let state = item.as_ref().map(|i| format!("{} {}", i["type"], i["status"])).unwrap_or_else(|| "no item/completed of it".into());
    let diff = item.as_ref().and_then(|i| i.get("changes")).map(|c| c.to_string()).unwrap_or_default();
    case.finding(label, Verdict::Found, format!("the item: {state}; {what}{}", if diff.is_empty() { String::new() } else { format!("; the item's changes {diff}") }));
    r.codex.close();
    Some(req)
}

/// M13. Given: a command approval, answered once with each option it offers. Expected (6.2):
/// each answer is resolved and the turn goes on as the answer says. 0.174.0: offers `accept`,
/// `acceptWithExecpolicyAmendment`, `cancel`; the first two: resolved, item completed, turn
/// completed; `cancel`: item declined, turn interrupted; `decline` and `acceptForSession` are
/// not offered.
fn m13_command_approval_answered(case: &Case) {
    let call = || stream::escalated("call_cmd", "/bin/echo m13");
    let probe = answered(case, "probe: the options offered", call(), Config::default(), json!({}), "item/commandExecution/requestApproval", |_| None).expect("a command approval");
    let offered = probe["params"]["availableDecisions"].as_array().cloned().unwrap_or_default();
    case.rec.note("offered", json!(offered));
    let names: Vec<String> = offered.iter().map(|o| o.as_str().map(str::to_string).unwrap_or_else(|| o.as_object().unwrap().keys().next().unwrap().clone())).collect();
    for opt in ["accept", "acceptForSession", "acceptWithExecpolicyAmendment", "decline", "cancel"] {
        let Some(k) = names.iter().position(|n| n == opt) else {
            case.finding(&format!("command, {opt}"), Verdict::NotTriggered, format!("not offered; offered {names:?}"));
            continue;
        };
        let decision = offered[k].clone();
        answered(case, &format!("command, {opt}"), call(), Config::default(), json!({}), "item/commandExecution/requestApproval", |_| Some(json!({"decision": decision})));
    }
}

/// M14. Given: a file approval under a read-only sandbox, answered `accept`,
/// `acceptForSession`, `decline`, `cancel`. Expected (6.2): as for commands. 0.174.0: accept
/// and acceptForSession: item completed, turn completed; decline: item declined, turn
/// completed; cancel: no `item/completed`, turn interrupted; the diff is in the item's
/// `changes`.
fn m14_file_approval_answered(case: &Case) {
    for opt in ["accept", "acceptForSession", "decline", "cancel"] {
        answered(case, &format!("file, {opt}"), stream::add_file("call_file", "approved.txt"), Config::default(), json!({"sandbox": "read-only"}), "item/fileChange/requestApproval", |req| {
            case.rec.note("file request", json!({"availableDecisions": req["params"].get("availableDecisions")}));
            Some(json!({"decision": opt}))
        });
    }
}

/// M15. Given: a permissions approval, answered with a grant for the turn, for the session, and
/// a denial. Expected: resolved, the turn goes on. 0.174.0: resolved, then the turn completed,
/// all three; no frame says what was granted, and no item.
fn m15_permissions_approval_answered(case: &Case) {
    let cfg = Config { features: "request_permissions_tool = true", ..Default::default() };
    for (label, scope, grant) in [("permissions, grant for the turn", "turn", true), ("permissions, grant for the session", "session", true), ("permissions, denial", "turn", false)] {
        let call = |h_work: &str| stream::function("call_perm", "request_permissions", json!({"reason": "Read the measured directory", "permissions": {"file_system": {"read": [h_work]}}}));
        // The directory is the run's own; the stream's script is made before it, so the call names
        // the run's working directory through a placeholder Codex resolves as written.
        let q = stream::Queue::new();
        let (mut r, _t, turn_id, m) = {
            let stream_ = Stream::start(case.rec.clone(), q.script());
            let home = Home::new(&case.rec, &stream_.base_url(), cfg.top, cfg.features, cfg.tables);
            q.call(call(&home.work_str()));
            let mut codex = start(case, &home, true, &[]);
            let t = thread_start(&mut codex, thread_params(&home, "user", json!({})));
            let m = codex.mark();
            let id = turn(&mut codex, &t, "go", "act-1");
            (Run { stream: stream_, home, codex }, t, id, m)
        };
        let Some((_, req)) = r.codex.request(m, STEP).filter(|(_, f)| method(f) == "item/permissions/requestApproval") else {
            case.finding(label, Verdict::NotTriggered, format!("no permissions request; outline {:?}", outline(&r.codex, m)));
            r.codex.close();
            continue;
        };
        let asked_for = req["params"]["permissions"].clone();
        let at = r.codex.mark();
        r.codex.answer(&req["id"], json!({"permissions": if grant { asked_for.clone() } else { json!({}) }, "scope": scope}));
        let what = after(&r.codex, at, &req["id"], &turn_id);
        let says = r.codex.frames()[at..].iter().filter(|f| f.to_string().contains("granted") || method(f).contains("ermission")).map(|f| method(f).to_string()).collect::<Vec<_>>();
        case.finding(label, Verdict::Found, format!("asked {asked_for}; {what}; frames that may say what was granted: {says:?}"));
        r.codex.close();
    }
}

/// M16. Given: a command that needs the network under the sandbox. Expected: Codex offers
/// `applyNetworkPolicyAmendment`. 0.174.0: not triggered, the command ran with no request.
fn m16_amend_network(case: &Case) {
    let q = stream::Queue::new();
    q.call(stream::command("call_net", "/usr/bin/curl -sS -m 5 https://example.com -o /dev/null; echo exit=$?"));
    let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), json!({}));
    let req = r.codex.request(m, WINDOW);
    let offered = req.as_ref().map(|(_, f)| f["params"]["availableDecisions"].to_string()).unwrap_or_default();
    if let Some((_, f)) = &req {
        r.codex.answer(&f["id"], json!({"decision": "cancel"}));
    }
    r.codex.turn_end(m, Some(&turn_id), STEP);
    case.finding("applyNetworkPolicyAmendment offered", if offered.contains("applyNetworkPolicyAmendment") { Verdict::Found } else { Verdict::NotTriggered }, format!("request {:?}, offered {offered}; outline {:?}", req.map(|x| method(&x.1).to_string()), outline(&r.codex, m)));
    r.codex.close();
}

// ---- M17 --------------------------------------------------------------------------------

/// M17. Given: an approval of each kind (command, file, permissions) left unanswered through
/// one window of silence, and through a steer of its turn. Expected (the premise): nothing but
/// an answer ends it. 0.174.0: none ended within the window or through a steer (the steer is
/// answered `{turnId}`): unknown beyond the window.
fn m17_unanswered_approvals(case: &Case) {
    let kinds: Vec<(&str, Box<dyn Fn(&Home) -> Value>, Config, Value)> = vec![
        ("command", Box::new(|_| stream::escalated("call_c", "/bin/echo m17")), Config::default(), json!({})),
        ("file", Box::new(|_| stream::add_file("call_f", "m17.txt")), Config::default(), json!({"sandbox": "read-only"})),
        ("permissions", Box::new(|h: &Home| stream::function("call_p", "request_permissions", json!({"reason": "Read it", "permissions": {"file_system": {"read": [h.work_str()]}}}))), Config { features: "request_permissions_tool = true", ..Default::default() }, json!({})),
    ];
    for (kind, call, cfg, extra) in kinds {
        let q = stream::Queue::new();
        let stream_ = Stream::start(case.rec.clone(), q.script());
        let home = Home::new(&case.rec, &stream_.base_url(), cfg.top, cfg.features, cfg.tables);
        q.call(call(&home));
        let mut c = start(case, &home, true, &[]);
        let t = thread_start(&mut c, thread_params(&home, "user", extra));
        let m = c.mark();
        let turn_id = turn(&mut c, &t, "go", "act-m17");
        let Some((_, req)) = c.request(m, STEP) else {
            case.finding(&format!("{kind}: unanswered"), Verdict::NotTriggered, format!("no request; outline {:?}", outline(&c, m)));
            c.close();
            continue;
        };
        let at = c.mark();
        std::thread::sleep(WINDOW);
        let quiet = resolved(&c, at, &req["id"], Duration::ZERO).is_none() && c.turn_end(at, None, Duration::ZERO).is_none();
        case.finding(&format!("{kind}: through one window of silence"), if quiet { Verdict::Unknown } else { Verdict::Found }, if quiet { format!("nothing ended it: unknown beyond the window ({WINDOW:?})") } else { format!("ended: {:?}", outline(&c, at)) });
        let at = c.mark();
        let steer = c.call("turn/steer", json!({"threadId": t, "expectedTurnId": turn_id, "input": [{"type": "text", "text": "steer"}]}));
        std::thread::sleep(WINDOW);
        let res = resolved(&c, at, &req["id"], Duration::ZERO);
        case.finding(&format!("{kind}: through a steer of its turn"), if res.is_none() { Verdict::Unknown } else { Verdict::Found }, format!("steer reply {steer:?}; resolved {}; outline {:?}", res.is_some(), outline(&c, at)));
        let _ = c.call("turn/interrupt", json!({"threadId": t, "turnId": turn_id}));
        c.turn_end(at, Some(&turn_id), STEP);
        c.close();
    }
}

// ---- M18 --------------------------------------------------------------------------------

/// M18. Given: an answer `accept` and an interrupt written back to back, in both orders, eight
/// runs each. Expected: one of them wins, and the frames say which. 0.174.0: in all 16 runs the
/// request is resolved before the turn ends, the item declined or failed (both in each order),
/// the turn interrupted; the command never completed as run.
fn m18_answer_and_interrupt(case: &Case) {
    for answer_first in [true, false] {
        let q = stream::Queue::new();
        let mut r = run(case, q.script(), Config::default());
        let mut tally = std::collections::BTreeMap::<String, usize>::new();
        for k in 0..8 {
            // The call alone: an interrupted turn asks the model for nothing more.
            q.push(stream::items("resp_m18", vec![stream::escalated(&format!("call_m18_{k}"), "/bin/echo m18")]));
            let t = thread_start(&mut r.codex, thread_params(&r.home, "user", json!({})));
            let m = r.codex.mark();
            let turn_id = turn(&mut r.codex, &t, "go", &format!("act-m18-{k}"));
            let (_, req) = r.codex.request(m, STEP).expect("a request");
            let at = r.codex.mark();
            let interrupt = json!({"id": 9000 + k, "method": "turn/interrupt", "params": {"threadId": t, "turnId": turn_id}});
            let ans = json!({"id": req["id"], "result": {"decision": "accept"}});
            let (a, b) = if answer_first { (ans, interrupt) } else { (interrupt, ans) };
            r.codex.write(&a);
            r.codex.write(&b);
            let end = r.codex.turn_end(at, Some(&turn_id), STEP);
            std::thread::sleep(Duration::from_millis(500));
            let res = resolved(&r.codex, at, &req["id"], Duration::ZERO).map(|x| x.0);
            let item = item_completed(&r.codex, m, str_at(&req, "/params/itemId"), Duration::ZERO).map(|(i, f)| (i, f["params"]["item"]["status"].as_str().unwrap_or("").to_string(), f["params"]["item"]["exitCode"].clone()));
            let endi = end.as_ref().map(|x| x.0);
            let order = match (res, endi) {
                (Some(x), Some(y)) if x < y => "resolved before the end",
                (Some(_), Some(_)) => "resolved after the end",
                (None, Some(_)) => "no resolved (0.5 s after the end)",
                _ => "no end",
            };
            let line = format!("{order}; item {:?}; turn {}", item.as_ref().map(|i| format!("{} exit {}", i.1, i.2)), end.map(|e| e.1["params"]["turn"]["status"].to_string()).unwrap_or_default());
            *tally.entry(line.clone()).or_default() += 1;
            case.rec.note("m18 run", json!({"answer_first": answer_first, "k": k, "says": line}));
        }
        case.finding(&format!("{} first, eight runs", if answer_first { "the answer" } else { "the interrupt" }), Verdict::Found, format!("{tally:?}"));
        r.codex.close();
    }
}

// ---- M19 --------------------------------------------------------------------------------

/// M19. Given: a configuration that drops `WORKRIVER_*` and replaces the PATH; the five
/// variables set at a start and at a resume; the control with nothing set. Expected: the five
/// reach the tool. 0.174.0: they do, at a start and at a resume, with Codex's own folder before
/// the PATH given; the control loses the four.
fn m19_tool_environment(case: &Case) {
    let tables = "[shell_environment_policy]\nexclude = [\"WORKRIVER_*\"]\nset = { PATH = \"/usr/bin:/bin\" }\n";
    let host = [("WORKRIVER_TOKEN", "host-value"), ("WORKRIVER_AGENT", "host/1/value"), ("WORKRIVER_HOME", "/nonexistent/host"), ("WORKRIVER_PORT", "1")];
    let print = "printf '%s\\n' \"T=$WORKRIVER_TOKEN\" \"A=$WORKRIVER_AGENT\" \"H=$WORKRIVER_HOME\" \"P=$WORKRIVER_PORT\" \"PATH=$PATH\"";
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
                c.call("thread/resume", p).expect("resume");
            }
            let call_id = format!("call_env_{label}");
            q.call(stream::command(&call_id, print));
            let m = c.mark();
            turn(&mut c, &t, "print", &format!("act-m19-{label}"));
            let out = item_completed(&c, m, &call_id, STEP).map(|(_, f)| f["params"]["item"]["aggregatedOutput"].as_str().unwrap_or("").to_string()).unwrap_or_default();
            c.turn_end(m, None, STEP);
            let want = five(TOKEN);
            let ok = out.contains(&format!("T={TOKEN}")) && out.contains("A=measure/1/agent") && out.contains("H=/nonexistent/workriver-home") && out.contains("P=47999") && out.lines().any(|l| l.starts_with("PATH=") && l.ends_with(want["PATH"].as_str().unwrap()));
            let lost = out.contains("T=\n") && out.contains("A=\n");
            let (point, v) = if set { (format!("the five set, at a {label}"), verdict(ok)) } else { (format!("control, nothing set, at a {label}: the four lost"), verdict(lost)) };
            case.finding(&point, v, format!("the tool printed {out:?}"));
        }
        c.close();
    }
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
/// accepted and the model is told. 0.174.0: `{}` both times, the model's next input carries one
/// consent after one call and two after two; the unchanged body is refused ("unknown variant
/// `unifiedExec`"); an unknown thread is refused.
fn m20_retry_action(case: &Case) {
    let q = stream::Queue::new();
    q.call(stream::escalated("call_den", "/bin/echo m20"));
    let mut r = run(case, q.script(), Config::default());
    let t = thread_start(&mut r.codex, thread_params(&r.home, "auto_review", json!({})));
    let m = r.codex.mark();
    let first = turn(&mut r.codex, &t, "go", "act-m20");
    let (_, rev) = r.codex.method(m, "item/autoApprovalReview/completed", STEP).expect("the review");
    r.codex.turn_end(m, Some(&first), STEP);
    let review = rev["params"].clone();
    case.finding("the review denied", verdict(review["review"]["status"] == "denied"), format!("{}", review["review"]));
    let event = terminal_event(&review, &r.home.work_str());
    let cases = [("the assessment built as the terminal builds it", json!({"threadId": t, "event": event})), ("the notice's body sent unchanged", json!({"threadId": t, "event": review})), ("an unknown thread", json!({"threadId": "00000000-0000-4000-8000-000000000000", "event": event}))];
    for (label, p) in cases {
        let res = r.codex.call("thread/approveGuardianDeniedAction", p);
        case.finding(label, Verdict::Found, format!("{res:?}"));
        if label.starts_with("the assessment") {
            consents(case, &mut r, &t, "after one call");
            let again = r.codex.call("thread/approveGuardianDeniedAction", json!({"threadId": t, "event": event}));
            case.finding("the same call a second time", Verdict::Found, format!("{again:?}"));
            consents(case, &mut r, &t, "after two calls");
        }
    }
    r.codex.close();
}

/// A model turn; how many consents its input carries.
fn consents(case: &Case, r: &mut Run, t: &str, label: &str) {
    let n = r.stream.calls().len();
    let m = r.codex.mark();
    turn(&mut r.codex, t, "next", &format!("act-m20-{}", label.replace(' ', "-")));
    r.codex.turn_end(m, None, STEP);
    let call = stream::Call { n, body: r.stream.calls()[n].clone() };
    let k = call.texts("developer").iter().filter(|d| d.contains("Approved action")).count();
    case.finding(&format!("the model's next input, {label}: consents"), Verdict::Found, format!("{k}"));
}

/// M21. Given: a review that times out (its limit 1 s in the temporary configuration).
/// Expected: the command does not run. 0.174.0: the review times out, the command fails, no
/// request reaches the client, the turn completes.
fn m21_review_timeout(case: &Case) {
    let q = stream::Queue::new();
    q.call(stream::escalated("call_to", "/bin/echo m21"));
    let gate = stream::Gate::new();
    q.push_review(stream::held("resp_review_held", gate.clone(), vec![]));
    let mut r = run(case, q.script(), Config { tables: "[auto_review]\ntimeout_ms = 1000", ..Default::default() });
    let t = thread_start(&mut r.codex, thread_params(&r.home, "auto_review", json!({})));
    let m = r.codex.mark();
    let id = turn(&mut r.codex, &t, "go", "act-m21");
    let rev = r.codex.method(m, "item/autoApprovalReview/completed", STEP);
    let end = r.codex.turn_end(m, Some(&id), STEP);
    gate.release();
    let item = item_completed(&r.codex, m, "call_to", Duration::ZERO).map(|(_, f)| f["params"]["item"]["status"].clone());
    let req = r.codex.frames()[m..].iter().any(|f| f.get("id").is_some() && f.get("method").is_some());
    case.finding("timedOut, the command failed, no request", verdict(rev.as_ref().is_some_and(|x| x.1["params"]["review"]["status"] == "timedOut") && item == Some(json!("failed")) && !req), format!("review {:?}; item {item:?}; a request {req}; end {:?}", rev.map(|x| x.1["params"]["review"].clone()), end.map(|e| e.1["params"]["turn"]["status"].clone())));
    r.codex.close();
}

// ---- Q0 to Q4 ---------------------------------------------------------------------------

/// The question feature, set at the thread's start as N2.0 set it.
fn feature_at_start() -> Value {
    json!({"config": {"features.default_mode_request_user_input": true}})
}

/// The question's request, or what came instead: the call's output the model was given.
fn question_outcome(r: &Run, m: usize, call_id: &str, limit: Duration) -> Result<Value, String> {
    if let Some((_, f)) = r.codex.wait(m, limit, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput") {
        return Ok(f);
    }
    let out = r.stream.calls().iter().find_map(|b| stream::Call { n: 0, body: b.clone() }.output_of(call_id).cloned());
    Err(format!("no request; the call's output to the model: {out:?}; outline {:?}", outline(&r.codex, m)))
}

/// Q0. Given: the model calls `request_user_input`, the question feature not set; and the
/// asynchronous question tool 0.174.0 offers, with and without the feature. Expected (OPEN 18):
/// no request to the client. 0.174.0: no request; the model is told "request_user_input is
/// unavailable in Default mode". The asynchronous tool (not foreseen) sends no request either:
/// the model gets `{"accepted":true}`, the client an `agentMessage` with `delivery: "async"` and
/// the questions, and the turn goes on.
fn q0_question_without_the_feature(case: &Case) {
    for (label, call, extra) in [
        ("Q0: request_user_input, the feature not set", question_call("call_q", shade_question()), json!({})),
        ("request_user_input_async, the feature not set", stream::function("call_q", "request_user_input_async", json!({"questions": [{"title": "Which shade?", "options": ["Blue", "Green"]}]})), json!({})),
        ("request_user_input_async, the feature set at the start", stream::function("call_q", "request_user_input_async", json!({"questions": [{"title": "Which shade?", "options": ["Blue", "Green"]}]})), feature_at_start()),
    ] {
        let q = stream::Queue::new();
        q.call(call);
        let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), extra);
        let end = r.codex.turn_end(m, Some(&turn_id), WINDOW);
        match question_outcome(&r, m, "call_q", Duration::ZERO) {
            Ok(f) => {
                case.finding(label, Verdict::Found, format!("a request came: {}", f["params"]));
                r.codex.answer(&f["id"], json!({"answers": {}}));
            }
            Err(e) => case.finding(label, Verdict::NotFound, format!("{e}; turn end {:?}", end.map(|x| x.1["params"]["turn"]["status"].clone()))),
        }
        // Anything else that names the call, for the asynchronous tool.
        let named: Vec<String> = r.codex.frames()[m..].iter().filter(|f| f.to_string().contains("call_q")).map(|f| method(f).to_string()).collect();
        case.rec.note("frames naming the call", json!(named));
        r.codex.close();
    }
}

/// Q1. Given: the feature set at the thread's start; a question with choices, one with
/// "other" and no choices, a secret one, a blocking one. Expected: a request
/// `item/tool/requestUserInput` with the question's fields. 0.174.0: the request comes,
/// `isBlocking` false, `autoResolutionMs` null, `isOther` true; a question with no choices is
/// refused before it is asked ("requires non-empty options"); `isSecret` stays false; no
/// blocking question can be made: those three not triggered.
fn q1_question_with_the_feature(case: &Case) {
    let mut other = shade_question();
    other[0]["options"] = json!([]);
    let mut secret = shade_question();
    secret[0]["is_secret"] = json!(true);
    let mut any_blocking = false;
    for (label, qs) in [("with choices", shade_question()), ("no choices (other)", other), ("secret (is_secret passed)", secret)] {
        let q = stream::Queue::new();
        q.call(question_call("call_q", qs));
        let (mut r, _t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
        match question_outcome(&r, m, "call_q", STEP) {
            Ok(f) => {
                let b = f["params"]["isBlocking"].clone();
                any_blocking |= b == json!(true);
                let flags: Vec<Value> = f["params"]["questions"].as_array().into_iter().flatten().map(|x| json!({"isOther": x["isOther"], "isSecret": x["isSecret"]})).collect();
                let secret_seen = f["params"]["questions"].as_array().into_iter().flatten().any(|x| x["isSecret"] == json!(true));
                let v = if label.starts_with("secret") && !secret_seen { Verdict::NotTriggered } else { Verdict::Found };
                case.finding(&format!("Q1 {label}"), v, format!("isBlocking {b}, autoResolutionMs {}, questions' flags {flags:?}", f["params"]["autoResolutionMs"]));
                r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": ["Blue"]}}}));
                r.codex.turn_end(m, Some(&turn_id), STEP);
            }
            Err(e) => case.finding(&format!("Q1 {label}"), Verdict::NotTriggered, e),
        }
        r.codex.close();
    }
    if !any_blocking {
        case.finding("Q1 a blocking question", Verdict::NotTriggered, "every question frame had isBlocking false");
    }
}

/// The question left unanswered, the script with further work after the question's call.
/// Returns the run when the turn completed with the question still open (Q4's condition).
/// Q2's and Q3's one script: the question's call, then further work (a command), then a
/// message. The pair built to tell what `isBlocking` means.
fn question_script() -> stream::Queue {
    let q = stream::Queue::new();
    q.push(stream::items("resp_q", vec![question_call("call_q", shade_question())]));
    q.push(stream::items("resp_more", vec![stream::command("call_more", "echo further")]));
    q.push(stream::items("resp_end", vec![stream::message("msg_end", "done")]));
    q
}

fn question_left(case: &Case, label: &str) -> Option<(Run, Value, usize)> {
    let q = question_script();
    let (r, _t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
    let Ok(f) = question_outcome(&r, m, "call_q", STEP) else {
        case.finding(label, Verdict::NotTriggered, "no question request came");
        return None;
    };
    let at = r.codex.mark();
    let models_at = r.stream.calls().len();
    std::thread::sleep(WINDOW);
    let more = r.stream.calls().len() - models_at;
    let end = r.codex.turn_end(at, Some(&turn_id), Duration::ZERO);
    let res = resolved(&r.codex, at, &f["id"], Duration::ZERO);
    let says = match (&end, &res) {
        (Some(_), None) => "the turn ends with it open",
        (_, Some(_)) => "Codex resolves it",
        (None, None) if more > 0 => "the turn goes on with it open",
        _ => "unknown",
    };
    case.finding(label, if says == "unknown" { Verdict::Unknown } else { Verdict::Found }, format!("{says}; isBlocking {}; requests to the model after the question: {more}; turn end {:?}; resolved {:?}; outline {:?}", f["params"]["isBlocking"], end.as_ref().map(|x| x.1["params"]["turn"]["status"].clone()), res.as_ref().map(|x| x.0 - at), outline(&r.codex, at)));
    if end.is_some() && res.is_none() { Some((r, f, at)) } else { None }
}

/// Q2. Given: the model asks a question and has a command and a message to follow; the
/// question is not answered. Expected (`isBlocking: false`): the turn goes on without an
/// answer. 0.174.0: within the window no further request to the model, no turn end, no
/// `serverRequest/resolved`: unknown, and with Q3 a contradiction of `isBlocking: false`.
fn q2_question_unanswered(case: &Case) {
    if let Some((r, _, _)) = question_left(case, "Q2 the question unanswered, one window") {
        case.finding("OPEN 15's condition: a completed turn with the question still open", Verdict::Found, "see Q2's frames");
        r.codex.close();
    }
}

/// Q3. Given: Q2's script, the question answered while its turn runs (three runs); the control
/// ends the same question by an interrupt. Expected: the answer reaches the model, and a frame
/// names the answered question. 0.174.0: after the answer the model is asked twice more and the
/// command runs; the answer is in the call's output to the model; no frame beside `resolved`
/// names the request or its item (no row of proof); the control ends interrupted and nothing
/// further runs.
fn q3_question_answered(case: &Case) {
    let mut sets: Vec<std::collections::BTreeSet<String>> = Vec::new();
    let mut reached = Vec::new();
    for k in 0..4 {
        let control = k == 3;
        let q = question_script();
        let (mut r, t, turn_id, m) = asked(case, &q, Config::default(), feature_at_start());
        let f = question_outcome(&r, m, "call_q", STEP).expect("the question's request");
        let item = str_at(&f, "/params/itemId").to_string();
        let text = format!("MEASURED-ANSWER-{k}-{}", Instant::now().elapsed().as_nanos() ^ (std::process::id() as u128));
        let at = r.codex.mark();
        let models_at = r.stream.calls().len();
        if control {
            let _ = r.codex.call("turn/interrupt", json!({"threadId": t, "turnId": turn_id}));
        } else {
            r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": [text]}}}));
        }
        r.codex.turn_end(at, Some(&turn_id), STEP);
        std::thread::sleep(WINDOW);
        let named: std::collections::BTreeSet<String> = r.codex.frames()[at..].iter().filter(|x| method(x) != "serverRequest/resolved" && (x.to_string().contains(&format!("\"{item}\"")) || x["params"]["requestId"] == f["id"])).map(|x| format!("{} {}", method(x), str_at(x, "/params/item/type"))).collect();
        let given = r.stream.calls().iter().any(|b| stream::Call { n: 0, body: b.clone() }.output_of("call_q").is_some_and(|o| o.to_string().contains(&text)));
        let res = resolved(&r.codex, at, &f["id"], Duration::ZERO).is_some();
        let more = r.stream.calls().len() - models_at;
        let further = r.stream.calls()[models_at..].iter().any(|b| b.to_string().contains("call_more"));
        case.rec.note("q3 after", json!({"run": k, "requests_to_the_model": more, "the_further_work_ran": further}));
        case.finding(&format!("Q3 {}: the further work ran", if control { "control, interrupted with no answer".to_string() } else { format!("answered, run {}", k + 1) }), verdict(further), format!("requests to the model after it: {more}; the text reached the model {given}; resolved {res}; frames naming the request or its item {named:?}; outline {:?}", outline(&r.codex, at)));
        if control {
            let common: std::collections::BTreeSet<String> = sets.iter().skip(1).fold(sets[0].clone(), |a, b| a.intersection(b).cloned().collect());
            let proof: Vec<&String> = common.difference(&named).collect();
            let all_reached = reached.iter().all(|x| *x);
            case.finding("Q3 a row of proof: text at the model, a frame in every answered run, absent from the control", verdict(all_reached && !proof.is_empty()), format!("text reached the model in every answered run {all_reached}; frames in every answered run and not in the control {proof:?}"));
        } else {
            sets.push(named);
            reached.push(given);
        }
        r.codex.close();
    }
}

/// Q4. Given: a question still open when its turn completed, answered then. Expected: what an
/// answer after the turn does. 0.174.0: not triggered, no turn completed with its question
/// open.
fn q4_question_answered_late(case: &Case) {
    let Some((mut r, f, _)) = question_left(case, "Q4 (its Q2 run)") else {
        case.finding("Q4 answered after the turn completed", Verdict::NotTriggered, "the turn did not complete with the question open");
        return;
    };
    let text = "MEASURED-LATE-ANSWER";
    let at = r.codex.mark();
    let models_at = r.stream.calls().len();
    r.codex.answer(&f["id"], json!({"answers": {"shade": {"answers": [text]}}}));
    std::thread::sleep(WINDOW);
    let res = resolved(&r.codex, at, &f["id"], Duration::ZERO).is_some();
    let started = r.codex.frames()[at..].iter().any(|x| method(x) == "turn/started");
    let given = r.stream.calls()[models_at..].iter().any(|b| b.to_string().contains(text));
    case.finding("Q4 answered after the turn completed", if res || started || given { Verdict::Found } else { Verdict::Unknown }, format!("resolved {res}; a turn started {started}; the model given the answer {given}; outline {:?}", outline(&r.codex, at)));
    r.codex.close();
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
/// with `limit` when given. Each reply is a frame, kept whole.
/// The pages read, and where the entry was.
fn list(c: &mut Codex, thread: Option<&str>, limit: Option<u64>, name: &str) -> (usize, Option<(usize, Value)>, Option<Value>, Vec<Value>) {
    let mut cursor: Option<Value> = None;
    let mut pages = 0;
    let mut found = None;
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
            Err(e) => return (pages, found, Some(e), replies),
            Ok(r) => {
                pages += 1;
                if found.is_none() {
                    found = entry_of(&r, name).map(|(_, e)| (pages, e.clone()));
                }
                replies.push(r.clone());
                match r.get("nextCursor").filter(|v| !v.is_null()) {
                    Some(n) if pages < 50 => cursor = Some(n.clone()),
                    _ => return (pages, found, None, replies),
                }
            }
        }
    }
}

/// What one run of F0 was: the question's request came (true), did not with the evidence
/// that names the call (false), or neither (unknown).
fn f0_one(case: &Case, k: usize, name: &str, file: Option<bool>, layer: Layer, resume: bool) -> (Option<bool>, Option<bool>) {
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
    // The control: the list without a thread's id, before the thread's start.
    let (_, before, _, _) = list(&mut c, None, None, name);
    // A configuration the version refuses: the run is not made, and says why.
    let probe = if resume { None } else { Some(c.call("thread/start", thread_params(&home, "user", extra.clone()))) };
    if let Some(Err(e)) = &probe {
        case.finding(&label, Verdict::NotTriggered, format!("not run: thread/start refused it: {e}"));
        c.close();
        return (None, None);
    }
    let t = if resume {
        let t = thread_start(&mut c, thread_params(&home, "user", extra.clone()));
        // A thread with no turn has nothing to resume from.
        let m = c.mark();
        let first = turn(&mut c, &t, "hello", &format!("act-f0-{k}-first"));
        c.turn_end(m, Some(&first), STEP).expect("the first turn ends");
        c.close();
        c = start(case, &home, true, &[]);
        let mut p = thread_params(&home, "user", extra.clone());
        p["threadId"] = json!(t);
        c.call("thread/resume", p).expect("resume");
        t
    } else {
        str_at(probe.unwrap().as_ref().unwrap(), "/thread/id").to_string()
    };
    let (pages, entry, err, replies) = list(&mut c, Some(&t), None, name);
    let secret_in_list = replies.iter().any(|r| r.to_string().contains(codex::home::SENTINEL));
    let mut small = String::new();
    if k <= 2 {
        if let Some((_, _)) = &entry {
            let place = entry_of(&replies[0], name).map(|x| x.0).unwrap_or(0);
            let limit = place.max(1) as u64;
            let (p2, e2, err2, r2) = list(&mut c, Some(&t), Some(limit), name);
            small = format!("; with limit {limit}: {p2} pages, the entry on page {:?}, error {err2:?}", e2.map(|x| x.0));
            if r2.iter().any(|r| r.to_string().contains(codex::home::SENTINEL)) {
                case.finding(&format!("{label}: the made-up value in a list reply"), Verdict::Found, "with the small limit");
            }
        }
    }
    let cfg = c.call("config/read", json!({"cwd": home.work_str(), "includeLayers": true}));
    let layers: Vec<String> = cfg.as_ref().ok().and_then(|v| v["layers"].as_array().cloned()).unwrap_or_default().iter().map(|l| l["name"].to_string()).collect();
    let secret_in_cfg = cfg.as_ref().map(|v| v.to_string().contains(codex::home::SENTINEL)).unwrap_or(false);
    let enabled = entry.as_ref().and_then(|(_, e)| e["enabled"].as_bool());
    // The turn.
    q.call(question_call("call_q", shade_question()));
    let m = c.mark();
    let turn_id = turn(&mut c, &t, "ask", &format!("act-f0-{k}"));
    let req = c.wait(m, WINDOW, |f| f.get("id").is_some() && method(f) == "item/tool/requestUserInput").map(|x| x.1);
    let kind = match &req {
        Some(f) => {
            c.answer(&f["id"], json!({"answers": {"shade": {"answers": ["Blue"]}}}));
            c.turn_end(m, Some(&turn_id), STEP);
            Some(true)
        }
        None => {
            let end = c.turn_end(m, Some(&turn_id), STEP);
            let out = stream_.calls().iter().find_map(|b| stream::Call { n: 0, body: b.clone() }.output_of("call_q").cloned());
            let text = out.as_ref().map(|o| o.to_string()).unwrap_or_default().to_lowercase();
            let unavailable = text.contains("not available") || text.contains("unavailable") || text.contains("unsupported") || text.contains("unknown tool");
            let completed = end.as_ref().is_some_and(|e| e.1["params"]["turn"]["status"] == "completed");
            case.rec.note("f0 call output", json!({"run": k, "output": out}));
            if unavailable && completed { Some(false) } else { None }
        }
    };
    case.finding(
        &label,
        match kind { None => Verdict::Unknown, Some(_) => Verdict::Found },
        format!(
            "the entry {:?} (enabled {enabled:?}) on page {:?} of {pages}, error {err:?}{small}; before the thread: {:?}; the request came {kind:?}; config/read layers {layers:?}, the made-up value in config/read {secret_in_cfg}, in a list reply {secret_in_list}",
            entry.as_ref().map(|x| &x.1["name"]), entry.as_ref().map(|x| x.0), before.map(|x| x.1["enabled"].clone())
        ),
    );
    c.close();
    drop(stream_);
    (enabled, kind)
}

/// F0. Given: ten runs that set the question feature in different places (the user file, a
/// profile, the project's file, the thread's configuration; at a start and a resume), each
/// reading `experimentalFeature/list` with the thread's id and then asking a question; a made-up
/// secret in the user file. Expected: the list says whether the feature is on exactly where a
/// question reaches the client. 0.174.0: the entry `default_mode_request_user_input` is enabled
/// exactly where the request came, in the eight runs made; the list without a thread's id gives
/// only the user file's value; the made-up secret appears in `config/read` (which the product
/// never calls) and in no list reply. A profile selected in the user file is refused by
/// `thread/start` ("legacy profile ... no longer supported"): runs 6 and 7 not run.
fn f0_question_feature_readable(case: &Case) {
    // The feature's name, from the list itself.
    let mut r = run(case, once(vec![]), Config::default());
    let all = r.codex.call("experimentalFeature/list", json!({})).expect("the list");
    let names: Vec<String> = all["data"].as_array().into_iter().flatten().filter_map(|e| e["name"].as_str().map(str::to_string)).collect();
    r.codex.close();
    let name = names.iter().find(|n| n.as_str() == "default_mode_request_user_input").or_else(|| names.iter().find(|n| n.contains("request_user_input"))).cloned();
    case.finding("the feature's entry in the list", if name.is_some() { Verdict::Found } else { Verdict::NotFound }, format!("{name:?}; every name: {names:?}"));
    let Some(name) = name else { return };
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
    let mut out = Vec::new();
    for (i, (file, layer, resume)) in runs.into_iter().enumerate() {
        let k = i + 1;
        // A run that ends unknown is made again, once.
        let mut got = f0_one(case, k, &name, file, layer, resume);
        if got.1.is_none() && !matches!(layer, Layer::Profile(_)) {
            got = f0_one(case, k, &name, file, layer, resume);
        }
        out.push((k, got));
    }
    let agree = out.iter().filter(|(_, (_, kind))| kind.is_some()).all(|(_, (en, kind))| *en == *kind);
    let both = out.iter().any(|(_, g)| *g == (Some(true), Some(true))) && out.iter().any(|(_, g)| *g == (Some(false), Some(false)));
    let first_five = out.iter().take(5).all(|(_, g)| g.1.is_some());
    case.finding("F0 the one statement", verdict(agree && both && first_five), format!("agree {agree}, a run of each kind {both}, runs 1-5 conclusive {first_five}; per run (enabled, request came): {out:?}"));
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
        ("q0_question_without_the_feature", q0_question_without_the_feature),
        ("q1_question_with_the_feature", q1_question_with_the_feature),
        ("q2_question_unanswered", q2_question_unanswered),
        ("q3_question_answered", q3_question_answered),
        ("q4_question_answered_late", q4_question_answered_late),
        ("f0_question_feature_readable", f0_question_feature_readable),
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

/// The tests that need no binary: not ignored, run in every mode.
fn plain() -> Vec<(&'static str, fn() -> Result<(), String>)> {
    vec![("a_kept_dump_names_no_machine", a_kept_dump_names_no_machine), ("a_difference_fails_a_case", a_difference_fails_a_case)]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--mcp-server") {
        std::process::exit(codex::mcp::serve(Path::new(&args[2])));
    }
    if args.get(1).map(String::as_str) == Some("--witness") {
        std::process::exit(witness_role(&args[2], &args[3]));
    }
    let ignored = args.iter().any(|a| a == "--ignored" || a == "--include-ignored");
    let filters: Vec<&String> = args[1..].iter().filter(|a| !a.starts_with('-')).collect();
    let chosen: Vec<(&str, Test)> = cases().into_iter().filter(|(n, _)| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()))).collect();
    let plain: Vec<_> = plain().into_iter().filter(|(n, _)| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()))).collect();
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
    let jobs: usize = std::env::var("CODEX_MEASURE_JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or(3);
    let m = codex::measured();
    let known = codex::expected::VERSIONS.iter().any(|(v, _)| *v == m.version);
    println!("codex {} ({}); {}", m.version, m.binary.display(), if known { "compared with its expectations" } else { "no expectations for this version: findings reported, not compared" });
    // M11 reports the largest frame of the run: it runs after all the others.
    let (last, rest): (Vec<_>, Vec<_>) = chosen.into_iter().partition(|(n, _)| n.starts_with("m11"));
    let failed = std::sync::Mutex::new(Vec::new());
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
                        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&case)));
                        let differs = match codex::expected::expected(&case.version, name) {
                            Some(e) if res.is_ok() => codex::expected::compare(&e, &case.findings()),
                            _ => Vec::new(),
                        };
                        let ok = res.is_ok() && differs.is_empty();
                        let text = case.finish(!ok);
                        let differs: String = differs.iter().map(|d| format!("  differs: {d}\n")).collect();
                        println!("test {name} ... {} ({:.1}s)\n{differs}{text}", if ok { "ok" } else { "FAILED" }, t0.elapsed().as_secs_f64());
                        if !ok {
                            failed.lock().unwrap().push(name);
                        }
                    }
                });
            }
        });
    }
    let mut failed = failed.into_inner().unwrap();
    failed.extend(run_plain());
    println!("\ntest result: {}. {} failed {:?}; {:.0}s", if failed.is_empty() { "ok" } else { "FAILED" }, failed.len(), failed, started.elapsed().as_secs_f64());
    if !failed.is_empty() {
        std::process::exit(101);
    }
}

