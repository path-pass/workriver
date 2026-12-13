//! The Real cases of the product's requests (sidecar.md 14.1.3, "Acceptance"; commit 6: A1, A2,
//! A5, A8, A11, Q5, Q6, R2; commit 7: D1, D2, D5): the Codex adapter and the real core on the
//! real binary ([`super::rig`]), each under the given of the use case its row names.
//!
//! **The reviewer.** The use cases that make Codex ask its client for an approval (M9, M13 to
//! M15, M18) start the thread with `approvalsReviewer: "user"`. The product starts every thread
//! under `auto` (5.1), where Codex's automatic review decides and no approval reaches the
//! client (M20, M21). So for those givens the test changes the product's `thread/start` on its
//! way to the binary ([`as_user`]): the reviewer `user`, and the sandbox the use case had. The
//! product's write is kept as it was made; everything Codex sends and everything the product
//! makes of it is the product's own. A question (Q5, Q6) and an MCP form (R2) reach the client
//! under `auto` itself, and run with no change.

use std::time::Duration;

use serde_json::{Value, json};
use workriver_sidecar::file::Row;
use workriver_sidecar::protocol::{Entry, EntryResult, EntryState, Settled, ToDaemon};
use workriver_sidecar::testing::{answer, given, prompt, stop};

use super::home::Home;
use super::point::{Point, Seen};
use super::product::{made, made_row, method, of_kind, run_stream, statements};
use super::rig::{Got, Product, Rewrite, launch};
use super::stream;
use super::{Case, Verdict};

/// The use case's thread on the way to the binary: the reviewer `user`, its sandbox, and any
/// further parameter of its own (a registered tool).
fn as_user(sandbox: Option<&'static str>, extra: Value) -> Rewrite {
    Some(Box::new(move |v: &mut Value| {
        if matches!(v["method"].as_str(), Some("thread/start" | "thread/resume")) {
            v["params"]["approvalsReviewer"] = json!("user");
            if let Some(s) = sandbox {
                v["params"]["sandbox"] = json!(s);
            }
            if let Value::Object(m) = &extra {
                for (k, x) in m {
                    v["params"][k] = x.clone();
                }
            }
        }
    }))
}

fn requests(g: &Got) -> Vec<&Row> {
    of_kind(g, "request")
}

fn seq_of(r: &Row) -> u64 {
    r.body["request"].as_u64().unwrap_or_else(|| super::point::broken(format!("a request row with no id: {}", r.body)))
}

fn turn_ended(g: &Got) -> bool {
    g.rows.iter().any(|r| r.kind == "turn" && r.body["phase"] == "ended")
}

/// One run: a message whose model's first step makes `calls`; `act` acts on what the product
/// shows (an answer, a stop); then the turn's end, and a short window for Codex's late frames.
fn run(case: &Case, calls: impl FnOnce(&Home) -> Vec<Value>, features: &str, tables: &str, rewrite: Rewrite, act: impl FnOnce(&mut Product)) -> Got {
    let q = stream::Queue::new();
    let (_s, home) = run_stream(case, q.script(), features, "", tables);
    q.push(stream::items("resp_ask", calls(&home)));
    let mut p = Product::start_with(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"), rewrite);
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    p.give(prompt("act-ask", 1, "go"));
    act(&mut p);
    p.until(super::STEP, turn_ended);
    p.until(Duration::from_secs(2), |_| false);
    p.close()
}

/// Waits for `n` request rows; their ids, in order.
fn asked(p: &mut Product, n: usize) -> Vec<u64> {
    p.needs(&format!("{n} request rows"), |g| requests(g).len() >= n);
    requests(&p.got).iter().map(|r| seq_of(r)).collect()
}

/// The frames to the daemon that settle request `seq`, with the lines read before each.
fn settled_of(g: &Got, seq: u64) -> Vec<(Settled, usize)> {
    g.sent.iter().zip(&g.sent_at).filter_map(|(f, at)| match f {
        ToDaemon::PendingSettled { request, how, .. } if *request == seq => Some((*how, *at)),
        _ => None,
    }).collect()
}

/// The results stated of entry `id`.
fn results(g: &Got, id: &str) -> Vec<EntryResult> {
    statements(g, id).into_iter().filter_map(|(e, _)| match e.state {
        EntryState::Ended { result, .. } => Some(result),
        _ => None,
    }).collect()
}

/// Codex's `serverRequest/resolved` of its id `id`: where.
fn resolved_at(g: &Got, id: &Value) -> Option<usize> {
    g.frames.iter().position(|f| method(f) == "serverRequest/resolved" && f.pointer("/params/requestId") == Some(id))
}

/// The reply written to Codex's request `id`.
fn reply_to_request<'a>(g: &'a Got, id: &Value) -> Option<&'a Value> {
    g.written.iter().find(|w| w.get("method").is_none() && w.get("id") == Some(id))
}

/// Settled `answered` at its write: the settling was sent before Codex's `resolved` of it was
/// read.
fn answered_at_write(g: &Got, seq: u64, id: &Value) -> Seen {
    let s = settled_of(g, seq);
    match (s.as_slice(), resolved_at(g, id)) {
        ([(how, at)], Some(r)) => Seen::is(Some(*how == Settled::Answered && *at <= r), format!("{how:?} after {at} lines, resolved at line {r}")),
        ([_], None) => Seen::NotSeen("no serverRequest/resolved of it".into()),
        (s, _) => Seen::No(format!("settled {s:?}")),
    }
}

fn no_request(name: &str) -> Point {
    Point::new(name).trigger("the request", Seen::NotSeen("no request row".into())).part("-", Seen::NotSeen(String::new()))
}

// ---- A1, A2 -----------------------------------------------------------------------------

const ANS: &str = "ans-a";

/// A use case's given: the model's calls, the features, and the sandbox.
type Given = (fn(&Home) -> Vec<Value>, &'static str, Option<&'static str>);

/// The given of each kind's use case (M13, M14, M15).
fn approval(kind: &str) -> Given {
    match kind {
        "command" => (|_| vec![stream::escalated("call_cmd", "/bin/echo a2")], "", None),
        "file" => (|_| vec![stream::add_file("call_file", "approved.txt")], "", Some("read-only")),
        _ => (|h| vec![stream::function("call_perm", "request_permissions", json!({"reason": "Read the measured directory", "permissions": {"file_system": {"read": [h.work_str()]}}}))], "request_permissions_tool = true", None),
    }
}

/// A1 and A2, Real (M13's, M14's and M15's given, the reviewer `user`): each option a request
/// offers, answered once in a run of its own: a command's three, a file's four, the three of
/// `permissions`. Expected (5.5; rule E): the request's options are what it lists, by
/// workriver's ids, each payload as it came; the reply is the option's payload as it came,
/// addressed by Codex's id; the request is settled `answered` at the write, before Codex's
/// `resolved` is read, once; the answer `effect` once; the agent not `blocked` after it; the
/// turn's end is a row of the output whatever the option. Red: a payload rebuilt from the id; a
/// word said at an item's or a turn's end; an outcome that differs by option.
pub fn a2_each_option_answered(case: &Case) {
    let mut probed = false;
    for (kind, options) in [("command", &["accept", "amend_exec_policy", "cancel"][..]), ("file", &["accept", "accept_session", "decline", "cancel"]), ("permissions", &["grant_turn", "grant_session", "deny"])] {
        for option in options {
            let (calls, features, sandbox) = approval(kind);
            let g = run(case, calls, features, "", as_user(sandbox, Value::Null), |p| {
                let seq = asked(p, 1)[0];
                p.give(answer(ANS, 1, seq, option));
            });
            if kind == "command" && !probed {
                probed = true;
                case.point(judge_a1(&g));
            }
            case.point(judge_answered(&format!("A2 {kind}, {option}"), kind, option, ANS, &g));
        }
    }
}

/// The command's options: the three 0.174.0 lists (M13), by workriver's ids, each payload
/// Codex's own decision as it came.
pub fn judge_a1(g: &Got) -> Point {
    let name = "A1 a command approval offers what it lists, by workriver's ids, each payload as it came";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "command") else { return no_request(name) };
    let options = r.body["options"].as_array().cloned().unwrap_or_default();
    let ids: Vec<&str> = options.iter().filter_map(|o| o["id"].as_str()).collect();
    let payloads: Vec<Value> = options.iter().map(|o| o["payload"].clone()).collect();
    let listed = r.body["native"].pointer("/params/availableDecisions").and_then(Value::as_array).cloned();
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("the ids", Seen::eq(Some(ids), vec!["accept", "amend_exec_policy", "cancel"]))
        .part("each payload Codex's decision as it came", Seen::eq(listed, payloads))
}

pub fn judge_answered(name: &str, kind: &str, option: &str, entry: &str, g: &Got) -> Point {
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == kind) else { return no_request(name) };
    let seq = seq_of(r);
    let id = r.body["native"]["id"].clone();
    let payload = r.body["options"].as_array().and_then(|o| o.iter().find(|x| x["id"] == option)).map(|x| x["payload"].clone());
    let want = payload.map(|p| if kind == "permissions" { p } else { json!({"decision": p}) });
    let reply = reply_to_request(g, &id).map(|w| w["result"].clone());
    let settled_row = g.rows.iter().find(|x| x.kind == "settled" && x.body["request"] == seq).map(|x| x.seq);
    let blocked_after = settled_row.map(|s| g.rows.iter().any(|x| x.kind == "state" && x.seq > s && x.body["state"] == "blocked"));
    let ended = g.rows.iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended");
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("the reply is the option's payload as it came", match (reply, want) {
            (Some(r), Some(w)) => Seen::eq(Some(r), w),
            (None, _) => Seen::No("no reply written".into()),
            (_, None) => Seen::No(format!("no option {option}")),
        })
        .part("settled answered at its write, once", answered_at_write(g, seq, &id))
        .part("the answer effect, once", Seen::eq(Some(results(g, entry)), vec![EntryResult::Effect]))
        .part("not blocked after it", Seen::is(blocked_after.map(|b| !b), ""))
        .part("the turn's end a row of the output", Seen::is(Some(ended.is_some()), format!("{:?}", ended.map(|e| &e.body))))
}

// ---- A5 ---------------------------------------------------------------------------------

/// A5, Real (M18's given, the reviewer `user`): a command's `accept` and a stop of ours in one
/// turn, both orders of writing. Expected (5.5; 4.5): the answer `effect` and its request
/// `answered` at the write, whatever its item did (the item's end is a row of the output); the
/// stop `effect`; the turn interrupted. Red: an answer put `unknown` because a stop was written
/// too, or because its item was declined; a request settled by its turn's end.
pub fn a5_an_answer_and_a_stop(case: &Case) {
    for (label, answer_first) in [("A5 the answer first", true), ("A5 the stop first", false)] {
        let g = run(case, |_| vec![stream::escalated("call_a5", "/bin/echo a5")], "", "", as_user(None, Value::Null), |p| {
            let seq = asked(p, 1)[0];
            let turn = requests(&p.got)[0].turn;
            let (a, s) = (answer(ANS, 1, seq, "accept"), stop("stop-a5", 1, turn));
            p.input(workriver_sidecar::core::Input::Frame(workriver_sidecar::protocol::FromDaemon::Give { deliveries: if answer_first { vec![a, s] } else { vec![s, a] } }));
        });
        case.point(judge_a5(label, &g));
    }
}

pub fn judge_a5(name: &str, g: &Got) -> Point {
    let Some(r) = requests(g).into_iter().next() else { return no_request(name) };
    let seq = seq_of(r);
    let how = g.rows.iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended").map(|x| x.body["how"].clone());
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("the answer effect", Seen::eq(Some(results(g, ANS)), vec![EntryResult::Effect]))
        .part("the request answered", Seen::eq(Some(settled_of(g, seq).into_iter().map(|s| s.0).collect::<Vec<_>>()), vec![Settled::Answered]))
        .part("the stop effect", Seen::eq(Some(results(g, "stop-a5")), vec![EntryResult::Effect]))
        .part("the turn interrupted", Seen::eq(how, json!("interrupted")))
}

// ---- A8 ---------------------------------------------------------------------------------

/// A8, Real (M9's given, the reviewer `user`): two approvals of one model step, both open
/// before either is answered, answered in reverse order with two different options. Expected:
/// each reply is addressed with its own request's id and built from its own option; each write
/// settles its own request, and each later `resolved` names its own and moves nothing. Red: a
/// word given to the request answered first.
pub fn a8_two_open_answered_in_reverse(case: &Case) {
    let g = run(case, |_| vec![stream::escalated("call_a", "/bin/echo a"), stream::escalated("call_b", "/bin/echo b")], "", "", as_user(None, Value::Null), |p| {
        let seqs = asked(p, 2);
        p.give(answer("ans-second", 1, seqs[1], "accept"));
        p.give(answer("ans-first", 1, seqs[0], "amend_exec_policy"));
    });
    case.point(judge_a8(&g));
}

pub fn judge_a8(g: &Got) -> Point {
    let name = "A8 two open at once, answered in reverse: each reply and each settling its own";
    let rs = requests(g);
    if rs.len() < 2 {
        return Point::new(name).trigger("two requests open", Seen::NotSeen(format!("{} request rows", rs.len()))).part("-", Seen::NotSeen(String::new()));
    }
    let mut p = Point::new(name).trigger("two requests open", Seen::Yes(String::new()));
    for (r, option, entry) in [(rs[0], "amend_exec_policy", "ans-first"), (rs[1], "accept", "ans-second")] {
        let id = r.body["native"]["id"].clone();
        let payload = r.body["options"].as_array().and_then(|o| o.iter().find(|x| x["id"] == option)).map(|x| json!({"decision": x["payload"]}));
        let label = r.body["item"].as_str().unwrap_or_default().to_owned();
        p = p
            .part(&format!("{label}: its reply, its own option"), Seen::eq(reply_to_request(g, &id).map(|w| w["result"].clone()), payload.unwrap_or(Value::Null)))
            .part(&format!("{label}: settled answered at its write, once"), answered_at_write(g, seq_of(r), &id))
            .part(&format!("{label}: its answer effect"), Seen::eq(Some(results(g, entry)), vec![EntryResult::Effect]));
    }
    p
}

// ---- A11 --------------------------------------------------------------------------------

/// A11, Real (M14's given, the reviewer `user`): a file approval. Expected (5.5, as corrected by
/// commit 6): the request names its `fileChange` item, and that item's `tool` row holds the
/// unified diff (4.3). The request row has no diff of its own.
/// Red: the request naming another item; a request row with a diff of its own.
pub fn a11_the_file_request_names_its_item(case: &Case) {
    let g = run(case, |_| vec![stream::add_file("call_file", "approved.txt")], "", "", as_user(Some("read-only"), Value::Null), |p| {
        let seq = asked(p, 1)[0];
        p.give(answer(ANS, 1, seq, "accept"));
    });
    case.point(judge_a11(&g));
}

pub fn judge_a11(g: &Got) -> Point {
    let name = "A11 a file request names the item whose tool row holds the diff";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "file") else { return no_request(name) };
    let item = r.body["item"].clone();
    let diffs: Vec<&Value> = of_kind(g, "tool").into_iter().filter(|t| t.body["item"] == item && t.body["tool"] == "file").map(|t| &t.body["diff"]).collect();
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("a tool row of its item with the diff", Seen::is(Some(diffs.iter().any(|d| d.as_str().is_some_and(|s| !s.is_empty()))), format!("item {item}, diffs {diffs:?}")))
        .part("no diff in the request row", Seen::is(Some(r.body.get("diff").is_none()), ""))
}

// ---- Q5, Q6 -----------------------------------------------------------------------------

const QUESTION_ON: &str = "default_mode_request_user_input = true";

/// Q5 and Q6, Real (Q1's and Q3's given; under `auto`, no change: a question reaches the
/// client). The question, then a command and a message to follow; answered `Blue`. And the
/// control: the same question ended by a stop of ours, unanswered. Expected (5.5): a request of
/// kind `question` with its `form` as 5.5 has it, the agent `blocked`; the answer written as
/// `{answers: {<id>: {answers: [...]}}}`; settled `answered` at its write, the agent `working`
/// while the turn goes on, the further command a row of the output. The control: `withdrawn`
/// at Codex's `resolved`. Red: `holds` read from `isBlocking`; a question's answer left begun
/// after its write; a question settled at its turn's end.
pub fn q5_q6_a_question(case: &Case) {
    let script = |_: &Home| vec![crate::question_call("call_q", crate::shade_question())];
    let more = |q: &stream::Queue| {
        q.push(stream::items("resp_more", vec![stream::command("call_more", "echo further > further.txt")]));
        q.push(stream::items("resp_end", vec![stream::message("msg_end", "done")]));
    };
    let answered = {
        let q = stream::Queue::new();
        let (_s, home) = run_stream(case, q.script(), QUESTION_ON, "", "");
        q.push(stream::items("resp_q", script(&home)));
        more(&q);
        let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
        p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
        p.give(prompt("act-q", 1, "go"));
        let seq = asked(&mut p, 1)[0];
        p.give(given(ANS, "answer", json!({"answer": {"generation": 1, "request": seq, "answer": {"shade": ["Blue"]}}}), 300, 0));
        p.until(super::STEP, turn_ended);
        p.until(Duration::from_secs(2), |_| false);
        p.close()
    };
    case.point(judge_q5(&answered));
    case.point(judge_q6(&answered));
    let control = run(case, script, QUESTION_ON, "", None, |p| {
        asked(p, 1);
        let turn = requests(&p.got)[0].turn;
        p.give(stop("stop-q", 1, turn));
    });
    case.point(judge_q6_control(&control));
}

pub fn judge_q5(g: &Got) -> Point {
    let name = "Q5 a question as a form, the agent blocked, the answer written as Codex reads it";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "question") else { return no_request(name) };
    let asked = r.body["native"].pointer("/params/questions").and_then(Value::as_array).cloned().unwrap_or_default();
    let form = r.body["form"]["questions"].as_array().cloned().unwrap_or_default();
    let same = asked.len() == form.len()
        && asked.iter().zip(&form).all(|(a, f)| {
            f["id"] == a["id"] && f["text"] == a["question"] && f["header"] == a["header"] && f["other"] == a["isOther"]
                && f["options"].as_array().map(|o| o.iter().map(|x| x["label"].clone()).collect::<Vec<_>>()) == a["options"].as_array().map(|o| o.iter().map(|x| x["label"].clone()).collect())
        });
    let blocked = g.rows.iter().any(|x| x.kind == "state" && x.seq > r.seq && x.body["state"] == "blocked");
    let id = r.body["native"]["id"].clone();
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("the form", Seen::is(Some(same && !form.is_empty() && r.body["options"].is_null()), format!("{form:?} of {asked:?}")))
        .part("blocked", Seen::is(Some(blocked), ""))
        .part("the answer as written", Seen::eq(reply_to_request(g, &id).map(|w| w["result"].clone()), json!({"answers": {"shade": {"answers": ["Blue"]}}})))
}

pub fn judge_q6(g: &Got) -> Point {
    let name = "Q6 a question answered: settled at its write, the agent working while its turn goes on";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "question") else { return no_request(name) };
    let seq = seq_of(r);
    let id = r.body["native"]["id"].clone();
    let settled = g.rows.iter().find(|x| x.kind == "settled" && x.body["request"] == seq).map(|x| x.seq);
    let end = g.rows.iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended").map(|x| x.seq);
    let working = match (settled, end) {
        (Some(s), Some(e)) => Some(g.rows.iter().any(|x| x.kind == "state" && x.seq > s && x.seq < e && x.body["state"] == "working")),
        _ => None,
    };
    let further = of_kind(g, "tool").iter().any(|t| t.body["item"] == "call_more" && t.body["phase"] == "completed");
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("settled answered at its write, once", answered_at_write(g, seq, &id))
        .part("the answer effect", Seen::eq(Some(results(g, ANS)), vec![EntryResult::Effect]))
        .part("working before the turn's end", Seen::is(working, format!("settled {settled:?}, the end {end:?}")))
        .part("the further command a row of the output", Seen::is(Some(further), ""))
}

pub fn judge_q6_control(g: &Got) -> Point {
    let name = "Q6 the control: a question ended by our stop is withdrawn at Codex's resolved";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "question") else { return no_request(name) };
    let seq = seq_of(r);
    let s = settled_of(g, seq);
    let at = resolved_at(g, &r.body["native"]["id"]);
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("withdrawn once, after its resolved was read", match (s.as_slice(), at) {
            ([(how, sent)], Some(r)) => Seen::is(Some(*how == Settled::Withdrawn && *sent > r), format!("{how:?} after {sent} lines, resolved at {r}")),
            ([_], None) => Seen::NotSeen("no resolved".into()),
            (s, _) => Seen::No(format!("{s:?}")),
        })
}

// ---- R2 ---------------------------------------------------------------------------------

/// R2, Real (M8's given). An MCP server's form (the server of the tests' binary in the user's
/// configuration, under `auto`); a call of a tool the test registers at the thread's start (a
/// change of the product's call on its way: the product registers none). Expected (5.5): the
/// form gets `{action: "decline"}`, the tool an error, each written before the next line is
/// read; no request; a notice the user sees; the turn completes; the registered tool's item
/// fails. Red: an error written to an MCP form; a refused request opened.
pub fn r2_refused_on_the_binary(case: &Case) {
    let reports = tempfile::tempdir().unwrap();
    case.rec.hide(reports.path().canonicalize().unwrap().to_str().unwrap(), "<reports>");
    let report = reports.path().join("r.jsonl");
    let mcp = crate::mcp_table("witness", &report, "default_tools_approval_mode = \"approve\"\ntool_timeout_sec = 20");
    let g = run(case, |_| vec![crate::mcp_ask_call()], "", &mcp, None, |_| {});
    super::mcp::reports(&report);
    case.point(judge_r2("R2 an MCP form is declined in its own words", "mcpServer/elicitation/request", &g));
    let dynamic = json!({"dynamicTools": [{"type": "function", "name": "measure_count", "description": "Count a sample", "inputSchema": {"type": "object", "properties": {"value": {"type": "integer"}}}}]});
    let g = run(case, |_| vec![stream::function("call_dyn", "measure_count", json!({"value": 1}))], "", "", as_user(None, dynamic), |_| {});
    case.point(judge_r2("R2 a registered tool's call is refused by an error", "item/tool/call", &g));
}

pub fn judge_r2(name: &str, want: &str, g: &Got) -> Point {
    let Some(i) = g.frames.iter().position(|f| f.get("id").is_some() && method(f) == want) else {
        let why = if turn_ended(g) { Seen::No("the turn ended with no such request".into()) } else { Seen::NotSeen("none".into()) };
        return Point::new(name).trigger("the request", why).part("-", Seen::NotSeen(String::new()));
    };
    let id = g.frames[i]["id"].clone();
    let w = g.written.iter().position(|w| w.get("method").is_none() && w.get("id") == Some(&id));
    let reply = w.map(|w| &g.written[w]);
    let right = match want {
        "mcpServer/elicitation/request" => reply.map(|r| r.get("result") == Some(&json!({"action": "decline"}))),
        _ => reply.map(|r| r["error"].is_object()),
    };
    let ended = g.frames.iter().find(|f| method(f) == "turn/completed").and_then(|f| f.pointer("/params/turn/status")).and_then(Value::as_str);
    let mut p = Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("its reply", Seen::is(right, format!("{reply:?}")))
        .part("written before the next line was read", Seen::is(w.map(|w| g.at[w] == i + 1), format!("{:?}", w.map(|w| g.at[w]))))
        .part("no request row", Seen::is(Some(requests(g).is_empty()), ""))
        .part("a notice the user sees", Seen::is(Some(of_kind(g, "notice").iter().any(|n| n.body["show"] == true && n.body["text"].as_str().is_some_and(|t| t.contains(want)))), ""))
        .part("the turn completed", Seen::eq(ended, "completed"));
    if want == "item/tool/call" {
        let item = g.frames.iter().find(|f| method(f) == "item/completed" && f.pointer("/params/item/type").and_then(Value::as_str) == Some("dynamicToolCall")).and_then(|f| f.pointer("/params/item/status")).and_then(Value::as_str);
        p = p.part("its item failed", Seen::eq(item, "failed"));
    }
    p
}

// ---- D1, D2, D5: auto -------------------------------------------------------------------

/// D1 and D2, Real (M20's given, the product's own `auto`: no change of its calls). The
/// scripted reviewer denies a command. Expected (5.5): a request `denied` with one option
/// `approve_retry`, a limit, the command, the rationale, the command's item; the agent not
/// `blocked`. Answered: one call `thread/approveGuardianDeniedAction`, nothing settled at its
/// write; at its reply `{}` the answer `effect` and the card `answered`. Red: a second option;
/// the agent blocked; the answer settled at its write; a call Codex refuses.
pub fn d1_d2_a_denial_answered(case: &Case) {
    let g = run(case, |_| vec![stream::escalated("call_den", "/bin/echo d1")], "", "", None, |p| {
        let seq = asked(p, 1)[0];
        p.give(answer(ANS, 1, seq, "approve_retry"));
        p.needs("the answer's end", |g| !results(g, ANS).is_empty());
    });
    case.point(judge_d1(&g));
    case.point(judge_d2(&g));
}

/// The review's `completed` frame of `status`.
fn review_of<'a>(g: &'a Got, status: &str) -> Option<&'a Value> {
    g.frames.iter().find(|f| method(f) == "item/autoApprovalReview/completed" && f.pointer("/params/review/status").and_then(Value::as_str) == Some(status))
}

pub fn judge_d1(g: &Got) -> Point {
    let name = "D1 a denial is a card: denied, one option, a limit, the command, the rationale, its item; not blocked";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "denied") else { return no_request(name) };
    let review = review_of(g, "denied").map(|f| &f["params"]);
    let ids: Vec<&str> = r.body["options"].as_array().map(|o| o.iter().filter_map(|x| x["id"].as_str()).collect()).unwrap_or_default();
    let item = review.and_then(|v| v["targetItemId"].as_str());
    let blocked = g.rows.iter().any(|x| x.kind == "state" && x.seq > r.seq && x.body["state"] == "blocked");
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("one option, approve_retry", Seen::eq(Some(ids), vec!["approve_retry"]))
        .part("a limit", Seen::is(Some(r.body["expires"].is_string()), format!("{}", r.body["expires"])))
        .part("the command, as the review names it", Seen::is(Some(r.body["summary"].as_str().is_some_and(|c| c.contains("/bin/echo d1")) && r.body["summary"] == review.map_or(Value::Null, |v| v["action"]["command"].clone())), format!("{}", r.body["summary"])))
        .part("the rationale", Seen::is(Some(r.body["why"].is_string() && r.body["why"] == review.map_or(Value::Null, |v| v["review"]["rationale"].clone())), format!("{}", r.body["why"])))
        .part("its item, the command's", Seen::is(Some(item.is_some() && r.body["item"].as_str() == item), format!("{} of {item:?}", r.body["item"])))
        .part("not blocked", Seen::is(Some(!blocked), ""))
}

pub fn judge_d2(g: &Got) -> Point {
    let name = "D2 the answer is one call, settled answered at its reply {}";
    let Some(r) = requests(g).into_iter().find(|r| r.body["kind"] == "denied") else { return no_request(name) };
    let seq = seq_of(r);
    let calls: Vec<&Value> = g.written.iter().filter(|w| w["method"] == "thread/approveGuardianDeniedAction").collect();
    let reply = calls.first().and_then(|c| g.frames.iter().position(|f| f.get("method").is_none() && f.get("id") == c.get("id")));
    let s = settled_of(g, seq);
    Point::new(name)
        .trigger("the request", Seen::Yes(String::new()))
        .part("one call", Seen::eq(Some(calls.len()), 1))
        .part("its reply {}", Seen::eq(reply.map(|i| g.frames[i]["result"].clone()), json!({})))
        .part("settled answered after its reply was read, once", match (s.as_slice(), reply) {
            ([(how, at)], Some(i)) => Seen::is(Some(*how == Settled::Answered && *at > i), format!("{how:?} after {at} lines, the reply at {i}")),
            ([_], None) => Seen::NotSeen("no reply".into()),
            (s, _) => Seen::No(format!("{s:?}")),
        })
        .part("the answer effect", Seen::eq(Some(results(g, ANS)), vec![EntryResult::Effect]))
}

/// D5, Real (M21's given): a review that times out (its limit 1 s in the temporary
/// configuration). Expected: a notice the user sees, no request. Red: a card for `timedOut`.
pub fn d5_a_review_that_timed_out(case: &Case) {
    let q = stream::Queue::new();
    let gate = stream::Gate::new();
    q.push_review(stream::held("resp_review_held", gate.clone(), vec![]));
    let (_s, home) = run_stream(case, q.script(), "", "", "[auto_review]\ntimeout_ms = 1000");
    q.push(stream::items("resp_ask", vec![stream::escalated("call_to", "/bin/echo d5")]));
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    p.give(prompt("act-d5", 1, "go"));
    p.until(super::STEP, turn_ended);
    gate.release();
    p.until(Duration::from_secs(2), |_| false);
    case.point(judge_d5(&p.close()));
}

pub fn judge_d5(g: &Got) -> Point {
    let name = "D5 a review that timed out is a notice, no request";
    if review_of(g, "timedOut").is_none() {
        let why = if turn_ended(g) { Seen::No("the turn ended with no review timed out".into()) } else { Seen::NotSeen("none".into()) };
        return Point::new(name).trigger("the review timed out", why).part("-", Seen::NotSeen(String::new()));
    }
    Point::new(name)
        .trigger("the review timed out", Seen::Yes(String::new()))
        .part("a notice the user sees", Seen::is(Some(of_kind(g, "notice").iter().any(|n| n.body["show"] == true && n.body["text"].as_str().is_some_and(|t| t.contains("/bin/echo d5")))), ""))
        .part("no request", Seen::is(Some(requests(g).is_empty()), ""))
}

// ---- the counter rows -------------------------------------------------------------------

fn pending_settled(request: u64, how: Settled) -> ToDaemon {
    ToDaemon::PendingSettled { seq: 50, request, how }
}

fn ended(id: &str, result: EntryResult) -> ToDaemon {
    ToDaemon::Entry(Entry { id: id.into(), state: EntryState::Ended { result, reason: None }, generation: Some(1), turn: Some(1) })
}

/// A `Got` of one request of `kind` (Codex's id 0, workriver's 3) whose option `option` has
/// `payload`; `reply` written to it; its settling sent after `settled_at` lines (Codex's
/// `resolved` is line 1); the answer's results; a state row after the settling.
#[allow(clippy::too_many_arguments)]
fn one(kind: &str, option: &str, payload: Value, reply: Value, settled_at: usize, how: Settled, results: &[EntryResult], after: &str) -> Got {
    let native = json!({"id": 0, "method": "item/x/requestApproval", "params": {"availableDecisions": [payload.clone()]}});
    let resolved = json!({"method": "serverRequest/resolved", "params": {"requestId": 0}});
    let rows = vec![
        made_row(3, "request", json!({"request": 3, "kind": kind, "item": "i", "options": [{"id": option, "payload": payload}], "form": null, "native": native}), Some(&native)),
        made_row(5, "settled", json!({"request": 3, "how": how}), None),
        made_row(6, "state", json!({"state": after}), None),
        made_row(7, "turn", json!({"phase": "ended", "how": "finished"}), None),
    ];
    let mut sent = vec![pending_settled(3, how)];
    sent.extend(results.iter().map(|r| ended(ANS, *r)));
    let mut g = made(vec![native, resolved], vec![json!({"id": 0, "result": reply})], rows, sent, false);
    g.sent_at = vec![settled_at; g.sent.len()];
    g
}

pub fn counters() -> Vec<crate::Counter> {
    use Verdict::{NotFound, Unknown};
    let mut out = Vec::new();
    let mut row = |case: &'static str, point: &str, what: &str, measured: Verdict, changed: Verdict, becomes: Verdict| out.push(crate::row(case, point, what, measured, changed, becomes));
    let effect = [EntryResult::Effect];

    // A1.
    let n = "A1 a command approval offers what it lists, by workriver's ids, each payload as it came";
    let amend = json!({"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["/bin/echo"]}});
    let listed = json!(["accept", amend, "cancel"]);
    let a1 = |ids: [&str; 3], payloads: Value| {
        let native = json!({"id": 0, "method": "item/commandExecution/requestApproval", "params": {"availableDecisions": listed}});
        let options: Vec<Value> = ids.iter().zip(payloads.as_array().unwrap()).map(|(i, p)| json!({"id": i, "payload": p})).collect();
        judge_a1(&made(vec![native.clone()], vec![], vec![made_row(3, "request", json!({"request": 3, "kind": "command", "options": options, "native": native}), None)], vec![], false)).verdict()
    };
    let base = a1(["accept", "amend_exec_policy", "cancel"], listed.clone());
    row("a2", n, "a decline offered that Codex did not list", base, a1(["accept", "decline", "cancel"], listed.clone()), NotFound);
    row("a2", n, "a payload rebuilt from the id", base, a1(["accept", "amend_exec_policy", "cancel"], json!(["accept", "acceptWithExecpolicyAmendment", "cancel"])), NotFound);
    row("a2", n, "no request", base, judge_a1(&made(vec![], vec![], vec![], vec![], false)).verdict(), Unknown);

    // A2: each of the ten points, against the same history of its kind.
    for (kind, options) in [("command", &["accept", "amend_exec_policy", "cancel"][..]), ("file", &["accept", "accept_session", "decline", "cancel"]), ("permissions", &["grant_turn", "grant_session", "deny"])] {
        for option in options {
            let n = format!("A2 {kind}, {option}");
            let payload = if kind == "permissions" { json!({"permissions": {}, "scope": "turn"}) } else { json!(option) };
            let reply = if kind == "permissions" { payload.clone() } else { json!({"decision": payload}) };
            let v = |g: Got| judge_answered(&n, kind, option, ANS, &g).verdict();
            let base = v(one(kind, option, payload.clone(), reply.clone(), 1, Settled::Answered, &effect, "working"));
            row("a2", &n, "a payload rebuilt", base, v(one(kind, option, payload.clone(), json!({"decision": "rebuilt"}), 1, Settled::Answered, &effect, "working")), NotFound);
            row("a2", &n, "settled at Codex's resolved, not at the write", base, v(one(kind, option, payload.clone(), reply.clone(), 2, Settled::Answered, &effect, "working")), NotFound);
            row("a2", &n, "withdrawn", base, v(one(kind, option, payload.clone(), reply.clone(), 1, Settled::Withdrawn, &effect, "working")), NotFound);
            row("a2", &n, "the answer unknown", base, v(one(kind, option, payload.clone(), reply.clone(), 1, Settled::Answered, &[EntryResult::Unknown], "working")), NotFound);
            row("a2", &n, "blocked after it", base, v(one(kind, option, payload.clone(), reply.clone(), 1, Settled::Answered, &effect, "blocked")), NotFound);
            row("a2", &n, "no request", base, v(made(vec![], vec![], vec![], vec![], false)), Unknown);
        }
    }

    // A5.
    for label in ["A5 the answer first", "A5 the stop first"] {
        let a5 = |how: Settled, answer: EntryResult, stop: EntryResult, turn: &str| {
            let rows = vec![made_row(3, "request", json!({"request": 3, "kind": "command"}), None), made_row(7, "turn", json!({"phase": "ended", "how": turn}), None)];
            judge_a5(label, &made(vec![], vec![], rows, vec![pending_settled(3, how), ended(ANS, answer), ended("stop-a5", stop)], false)).verdict()
        };
        let base = a5(Settled::Answered, EntryResult::Effect, EntryResult::Effect, "interrupted");
        row("a5", label, "the answer unknown for the stop", base, a5(Settled::Answered, EntryResult::Unknown, EntryResult::Effect, "interrupted"), NotFound);
        row("a5", label, "the request settled by the turn's end", base, a5(Settled::Withdrawn, EntryResult::Effect, EntryResult::Effect, "interrupted"), NotFound);
        row("a5", label, "the turn not interrupted", base, a5(Settled::Answered, EntryResult::Effect, EntryResult::Effect, "finished"), NotFound);
    }

    // A8.
    let n = "A8 two open at once, answered in reverse: each reply and each settling its own";
    let a8 = |swap: bool, at: usize| {
        let rq = |id: u64| json!({"id": id, "method": "item/commandExecution/requestApproval"});
        let (n0, n1) = (rq(0), rq(1));
        let rows = vec![
            made_row(3, "request", json!({"request": 3, "kind": "command", "item": "call_a", "options": [{"id": "amend_exec_policy", "payload": amend}, {"id": "accept", "payload": "accept"}], "native": n0}), None),
            made_row(4, "request", json!({"request": 4, "kind": "command", "item": "call_b", "options": [{"id": "amend_exec_policy", "payload": amend}, {"id": "accept", "payload": "accept"}], "native": n1}), None),
        ];
        let (r0, r1) = (json!({"decision": amend}), json!({"decision": "accept"}));
        let written = if swap { vec![json!({"id": 1, "result": r0}), json!({"id": 0, "result": r1})] } else { vec![json!({"id": 1, "result": r1}), json!({"id": 0, "result": r0})] };
        let frames = vec![n0.clone(), n1.clone(), json!({"method": "serverRequest/resolved", "params": {"requestId": 1}}), json!({"method": "serverRequest/resolved", "params": {"requestId": 0}})];
        let mut g = made(frames, written, rows, vec![pending_settled(4, Settled::Answered), pending_settled(3, Settled::Answered), ended("ans-second", EntryResult::Effect), ended("ans-first", EntryResult::Effect)], false);
        g.sent_at = vec![2, at, 2, at];
        judge_a8(&g).verdict()
    };
    let base = a8(false, 2);
    row("a8", n, "each reply built from the other's option", base, a8(true, 2), NotFound);
    row("a8", n, "the first settled only at its resolved", base, a8(false, 4), NotFound);
    row("a8", n, "one request", base, judge_a8(&made(vec![], vec![], vec![made_row(3, "request", json!({"request": 3}), None)], vec![], false)).verdict(), Unknown);

    // A11.
    let n = "A11 a file request names the item whose tool row holds the diff";
    let a11 = |item: &str, diff: Value, own: bool| {
        let mut req = json!({"request": 3, "kind": "file", "item": item});
        if own {
            req["diff"] = diff.clone();
        }
        judge_a11(&made(vec![], vec![], vec![made_row(2, "tool", json!({"item": "call_file", "tool": "file", "diff": diff}), None), made_row(3, "request", req, None)], vec![], false)).verdict()
    };
    let diff = json!("--- /dev/null\n+++ b/approved.txt\n@@ -0,0 +1,1 @@\n+measured\n");
    let changes = json!([{"path": "approved.txt", "kind": {"type": "add"}, "diff": "measured\n"}]);
    let base = a11("call_file", diff.clone(), false);
    row("a11", n, "the request names another item", base, a11("call_other", diff.clone(), false), NotFound);
    row("a11", n, "the item's row has no diff", base, a11("call_file", Value::Null, false), NotFound);
    row("a11", n, "the item's diff is empty", base, a11("call_file", json!(""), false), NotFound);
    row("a11", n, "the item's diff is the changes array", base, a11("call_file", changes, false), NotFound);
    row("a11", n, "a diff of the request's own", base, a11("call_file", diff, true), NotFound);

    // Q5.
    let n = "Q5 a question as a form, the agent blocked, the answer written as Codex reads it";
    let qs = json!([{"id": "shade", "header": "Shade", "question": "Which shade?", "isOther": true, "isSecret": false, "options": [{"label": "Blue"}, {"label": "Green"}]}]);
    let form = json!({"questions": [{"id": "shade", "header": "Shade", "text": "Which shade?", "other": true, "options": [{"label": "Blue"}, {"label": "Green"}]}]});
    let q5 = |form: Value, state: &str, reply: Value| {
        let native = json!({"id": 0, "method": "item/tool/requestUserInput", "params": {"questions": qs}});
        let rows = vec![made_row(3, "request", json!({"request": 3, "kind": "question", "options": null, "form": form, "native": native}), None), made_row(4, "state", json!({"state": state}), None)];
        judge_q5(&made(vec![native.clone()], vec![json!({"id": 0, "result": reply})], rows, vec![], false)).verdict()
    };
    let right = json!({"answers": {"shade": {"answers": ["Blue"]}}});
    let base = q5(form.clone(), "blocked", right.clone());
    let mut other = form.clone();
    other["questions"][0]["other"] = json!(false);
    row("q5", n, "isOther lost", base, q5(other, "blocked", right.clone()), NotFound);
    row("q5", n, "not blocked (holds read from isBlocking)", base, q5(form.clone(), "working", right), NotFound);
    row("q5", n, "the answer written as it came", base, q5(form, "blocked", json!({"shade": ["Blue"]})), NotFound);

    // Q6.
    let n = "Q6 a question answered: settled at its write, the agent working while its turn goes on";
    let q6 = |at: usize, state: &str, further: bool| {
        let native = json!({"id": 0, "method": "item/tool/requestUserInput"});
        let mut rows = vec![made_row(3, "request", json!({"request": 3, "kind": "question", "native": native}), None), made_row(5, "settled", json!({"request": 3, "how": "answered"}), None), made_row(6, "state", json!({"state": state}), None)];
        if further {
            rows.push(made_row(8, "tool", json!({"item": "call_more", "phase": "completed"}), None));
        }
        rows.push(made_row(9, "turn", json!({"phase": "ended"}), None));
        let mut g = made(vec![native.clone(), json!({"method": "serverRequest/resolved", "params": {"requestId": 0}})], vec![], rows, vec![pending_settled(3, Settled::Answered), ended(ANS, EntryResult::Effect)], false);
        g.sent_at = vec![at, at];
        judge_q6(&g).verdict()
    };
    let base = q6(1, "working", true);
    row("q5", n, "settled at its resolved", base, q6(2, "working", true), NotFound);
    row("q5", n, "blocked while the turn goes on", base, q6(1, "blocked", true), NotFound);
    row("q5", n, "the further command not run", base, q6(1, "working", false), NotFound);
    let n = "Q6 the control: a question ended by our stop is withdrawn at Codex's resolved";
    let ctl = |how: Settled, at: usize| {
        let native = json!({"id": 0, "method": "item/tool/requestUserInput"});
        let mut g = made(vec![native.clone(), json!({"method": "serverRequest/resolved", "params": {"requestId": 0}})], vec![], vec![made_row(3, "request", json!({"request": 3, "kind": "question", "native": native}), None)], vec![pending_settled(3, how)], false);
        g.sent_at = vec![at];
        judge_q6_control(&g).verdict()
    };
    let base = ctl(Settled::Withdrawn, 2);
    row("q5", n, "withdrawn at the turn's end, before its resolved", base, ctl(Settled::Withdrawn, 1), NotFound);
    row("q5", n, "gone", base, ctl(Settled::Gone, 2), NotFound);

    // R2.
    for (n, want, good) in [("R2 an MCP form is declined in its own words", "mcpServer/elicitation/request", json!({"id": 5, "result": {"action": "decline"}})), ("R2 a registered tool's call is refused by an error", "item/tool/call", json!({"id": 5, "error": {"code": -32601, "message": "workriver: not supported"}}))] {
        let r2 = |reply: Value, at: usize, opened: bool, item: &str| {
            let req = json!({"id": 5, "method": want, "params": {}});
            let frames = vec![req, json!({"method": "item/completed", "params": {"item": {"type": "dynamicToolCall", "status": item}}}), json!({"method": "turn/completed", "params": {"turn": {"status": "completed"}}})];
            let mut rows = vec![made_row(2, "notice", json!({"text": format!("the agent asked for something workriver cannot show: {want}"), "show": true}), None)];
            if opened {
                rows.push(made_row(3, "request", json!({"request": 3}), None));
            }
            let mut g = made(frames, vec![reply], rows, vec![], false);
            g.at = vec![at];
            judge_r2(n, want, &g).verdict()
        };
        let base = r2(good.clone(), 1, false, "failed");
        let wrong = if want == "item/tool/call" { json!({"id": 5, "result": {}}) } else { json!({"id": 5, "error": {"code": -32601}}) };
        row("r2", n, "the other kind of reply", base, r2(wrong, 1, false, "failed"), NotFound);
        row("r2", n, "written after a later line", base, r2(good.clone(), 2, false, "failed"), NotFound);
        row("r2", n, "a request opened", base, r2(good.clone(), 1, true, "failed"), NotFound);
        if want == "item/tool/call" {
            row("r2", n, "the item completed", base, r2(good, 1, false, "completed"), NotFound);
        }
    }
    // D1, D2, D5.
    let review = |status: &str| json!({"method": "item/autoApprovalReview/completed", "params": {"targetItemId": "call_den", "action": {"command": "/bin/zsh -c '/bin/echo d1'"}, "review": {"status": status, "rationale": "Scripted refusal."}}});
    let card = |options: Value, item: &str| made_row(3, "request", json!({"request": 3, "kind": "denied", "options": options, "expires": "2026-12-10T00:01:00Z", "summary": "/bin/zsh -c '/bin/echo d1'", "why": "Scripted refusal.", "item": item}), None);
    let one = json!([{"id": "approve_retry"}]);
    let n = "D1 a denial is a card: denied, one option, a limit, the command, the rationale, its item; not blocked";
    let d1 = |rows: Vec<Row>| judge_d1(&made(vec![review("denied")], vec![], rows, vec![], false)).verdict();
    let base = d1(vec![card(one.clone(), "call_den"), made_row(4, "state", json!({"state": "working"}), None)]);
    row("d1", n, "a second option", base, d1(vec![card(json!([{"id": "approve_retry"}, {"id": "decline"}]), "call_den")]), NotFound);
    row("d1", n, "another item", base, d1(vec![card(one.clone(), "call_other")]), NotFound);
    row("d1", n, "blocked (holds)", base, d1(vec![card(one, "call_den"), made_row(4, "state", json!({"state": "blocked"}), None)]), NotFound);
    let n = "D2 the answer is one call, settled answered at its reply {}";
    let d2 = |calls: usize, reply: Value, at: usize, how: Settled| {
        let written: Vec<Value> = (0..calls).map(|k| json!({"id": 9 + k, "method": "thread/approveGuardianDeniedAction"})).collect();
        let mut g = made(vec![review("denied"), json!({"id": 9, "result": reply})], written, vec![made_row(3, "request", json!({"request": 3, "kind": "denied"}), None)], vec![pending_settled(3, how), ended(ANS, EntryResult::Effect)], false);
        g.sent_at = vec![at, at];
        judge_d2(&g).verdict()
    };
    let base = d2(1, json!({}), 2, Settled::Answered);
    row("d1", n, "two calls", base, d2(2, json!({}), 2, Settled::Answered), NotFound);
    row("d1", n, "settled at its write", base, d2(1, json!({}), 1, Settled::Answered), NotFound);
    row("d1", n, "withdrawn", base, d2(1, json!({}), 2, Settled::Withdrawn), NotFound);
    row("d1", n, "another result", base, d2(1, json!({"x": 1}), 2, Settled::Answered), NotFound);
    let n = "D5 a review that timed out is a notice, no request";
    let d5 = |rows: Vec<Row>| judge_d5(&made(vec![review("timedOut")], vec![], rows, vec![], false)).verdict();
    let notice = made_row(2, "notice", json!({"text": "timed out: /bin/echo d5", "show": true}), None);
    let base = d5(vec![notice.clone()]);
    row("d5", n, "a card for timedOut", base, d5(vec![notice, made_row(3, "request", json!({"request": 3}), None)]), NotFound);
    row("d5", n, "no notice", base, d5(vec![]), NotFound);
    row("d5", n, "no review timed out", base, judge_d5(&made(vec![review("denied")], vec![], vec![], vec![], false)).verdict(), Unknown);
    out
}
