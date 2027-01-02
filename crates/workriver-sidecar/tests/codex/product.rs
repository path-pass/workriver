//! The Real cases of the product (sidecar.md 14.1.3, commit 5, "Acceptance"): the Codex
//! adapter and the real core on the real binary ([`super::rig`]), each under the given of the
//! use case its row names. A point's verdict is computed, as every case's, from what the
//! binary sent (its lines, by id) and what the product made of exactly those lines (rows whose
//! frame is that line, frames to the daemon, writes): found when the product did what its row
//! says, not found when it did otherwise, unknown when what it is about was not seen within
//! the window. Each point has counter rows in `every_case_can_fail`: the same judge, given
//! what a product that breaks its rule would have made.

use serde_json::{Value, json};
use workriver_sidecar::adapter::COMPACTED;
use workriver_sidecar::file::Row;
use workriver_sidecar::launch::Guide;
use workriver_sidecar::core::{Input, Timer};
use workriver_sidecar::protocol::{Entry, EntryResult, EntryState, ToDaemon};
use workriver_sidecar::testing::{asked_for, prompt};

use super::home::Home;
use super::point::{Point, Seen, broken};
use super::rig::{Got, Product, environment, launch};
use super::stream::{self, Call, Reply, Stream};
use super::{Case, Verdict, WINDOW};

// ---- what the judges share --------------------------------------------------------------

pub fn method(f: &Value) -> &str {
    f.get("method").and_then(Value::as_str).unwrap_or("")
}

/// The binary's reply to the last call of ours of `method`: where, and its result or error.
pub fn reply_to<'a>(g: &'a Got, m: &str) -> Option<(usize, Result<&'a Value, &'a Value>)> {
    reply_of(g, g.written.iter().rev().find(|w| method(w) == m)?)
}

/// The same, to the first call of `method`.
pub fn first_reply_to<'a>(g: &'a Got, m: &str) -> Option<(usize, Result<&'a Value, &'a Value>)> {
    reply_of(g, g.written.iter().find(|w| method(w) == m)?)
}

fn reply_of<'a>(g: &'a Got, call: &Value) -> Option<(usize, Result<&'a Value, &'a Value>)> {
    let id = call.get("id")?.clone();
    let (i, f) = g.frames.iter().enumerate().find(|(_, f)| f.get("method").is_none() && f.get("id") == Some(&id))?;
    Some((i, match f.get("error") {
        Some(e) => Err(e),
        None => Ok(f.get("result").unwrap_or_else(|| broken(format!("a reply to {id} with neither result nor error")))),
    }))
}

/// The rows whose frame is line `i` of the binary.
fn rows_of(g: &Got, i: usize) -> Vec<&Row> {
    g.rows.iter().filter(|r| r.raw.as_deref() == Some(g.lines[i].as_slice())).collect()
}

pub fn of_kind<'a>(g: &'a Got, kind: &str) -> Vec<&'a Row> {
    g.rows.iter().filter(|r| r.kind == kind).collect()
}

fn raw(r: &Row) -> Value {
    r.raw.as_deref().and_then(|b| serde_json::from_slice(b).ok()).unwrap_or(Value::Null)
}

fn version_of(agent: &str) -> Option<String> {
    agent.split_once('/').and_then(|(_, v)| v.split(' ').next()).filter(|v| !v.is_empty()).map(str::to_owned)
}

/// A row, as a counter row makes it.
pub fn made_row(seq: u64, kind: &str, body: Value, raw: Option<&Value>) -> Row {
    Row { seq, generation: 1, turn: 0, kind: kind.into(), at: String::new(), body, raw: raw.map(|v| v.to_string().into_bytes()) }
}

/// A `Got` of these lines and rows, as a counter row makes it.
pub fn made(frames: Vec<Value>, written: Vec<Value>, rows: Vec<Row>, sent: Vec<ToDaemon>, ended: bool) -> Got {
    let at = vec![0; written.len()];
    let sent_at = vec![0; sent.len()];
    Got { lines: frames.iter().map(|f| f.to_string().into_bytes()).collect(), frames, rows, sent, sent_at, written, at, ended }
}

pub fn run_stream(case: &Case, script: stream::Script, features: &str, top: &str, tables: &str) -> (Stream, Home) {
    let s = Stream::start(case.rec.clone(), script);
    let h = Home::new(&case.rec, &s.base_url(), top, features, tables);
    (s, h)
}

/// A message, and its turn to its end.
pub fn prompted(p: &mut Product, entry: &str, text: &str) {
    let from = p.got.rows.last().map_or(0, |r| r.seq);
    p.give(prompt(entry, 1, text));
    p.needs(&format!("the turn of {entry} ended"), |g| g.rows.iter().any(|r| r.seq > from && r.kind == "turn" && r.body["phase"] == "ended"));
}

/// The item kinds of the model (the adapter's list, 5.2).
const MODEL: &[&str] = &["agentMessage", "plan", "reasoning", "commandExecution", "fileChange", "mcpToolCall", "dynamicToolCall"];

/// The statements sent of entry `id`, with the lines read before each.
pub fn statements<'a>(g: &'a Got, id: &str) -> Vec<(&'a Entry, usize)> {
    g.sent.iter().zip(&g.sent_at).filter_map(|(f, at)| match f {
        ToDaemon::Entry(e) if e.id == id => Some((e, *at)),
        _ => None,
    }).collect()
}

/// The order of the prompt's turn the Codex adapter relies on (sidecar.md 5.2): the reply to
/// our `turn/start` first, then that turn's `turn/started`, its echo (the `userMessage` item,
/// started and completed) and its `turn/completed`. A Codex that sends any of them in another
/// order fails here, at the upgrade: the adapter does not handle it.
pub fn judge_order(label: &str, g: &Got) -> Point {
    let p = Point::new(format!("{label} the prompt's turn as Codex orders it: the reply to turn/start, turn/started, the echo, turn/completed"));
    let Some((reply, Ok(r))) = first_reply_to(g, "turn/start") else {
        return p.trigger("a reply of success to turn/start", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
    };
    let Some(t) = r.pointer("/turn/id").and_then(Value::as_str) else {
        broken(format!("a reply to turn/start that names no turn: {r}"))
    };
    let at = |m: &str, item: bool| {
        g.frames.iter().position(|f| {
            method(f) == m
                && if item {
                    f.pointer("/params/item/type").and_then(Value::as_str) == Some("userMessage") && f.pointer("/params/turnId").and_then(Value::as_str) == Some(t)
                } else {
                    f.pointer("/params/turn/id").and_then(Value::as_str) == Some(t)
                }
        })
    };
    let (started, echoed, echo_done, completed) = (at("turn/started", false), at("item/started", true), at("item/completed", true), at("turn/completed", false));
    p.trigger("a reply of success to turn/start", Seen::Yes(t.to_owned()))
        .part("the reply before turn/started", Seen::before(Some(reply), started))
        .part("turn/started before the echo", Seen::before(started, echoed))
        .part("the echo before turn/completed", Seen::before(echo_done, completed))
}

// ---- T1 ---------------------------------------------------------------------------------

const T1_GUIDE: &str = "MEASURED-T1-GUIDE: run workriver brief.";

/// What the five print (M19's command).
const PRINT: &str = "printf '%s\\n' \"WORKRIVER_TOKEN=$WORKRIVER_TOKEN\" \"WORKRIVER_AGENT=$WORKRIVER_AGENT\" \"WORKRIVER_HOME=$WORKRIVER_HOME\" \"WORKRIVER_PORT=$WORKRIVER_PORT\" \"PATH=$PATH\"";

/// T1, Real (M1's and M19's given). A start of the product, then a second generation that
/// resumes the thread; each runs a command that prints the five, under a user configuration
/// that drops `WORKRIVER_*` and replaces the PATH (so only the adapter's value can put them
/// there). Expected (5.1): `Up` with the thread, the model and the version Codex gave, the
/// guide for the start only; the mode asked in both calls; the five of the adapter's value in
/// the tool's output at both. Red: the environment set at the start and not at the resume; the
/// resume up on another thread; a guide reported of a resumed session.
pub fn t1_start_and_resume(case: &Case) {
    let q = stream::Queue::new();
    let tables = "[shell_environment_policy]\nexclude = [\"WORKRIVER_*\"]\nset = { PATH = \"/usr/bin:/bin\" }\n";
    let (_s, home) = run_stream(case, q.script(), "", "", tables);
    let file = home.root.join("output.sqlite");
    let guide = Guide { hash: "g-t1".into(), text: T1_GUIDE.into() };
    let mut gens = Vec::new();
    let mut thread = None;
    for generation in [1, 2] {
        let l = launch(case, &home, generation, thread.as_deref(), Some(guide.clone()));
        let mut p = Product::start(case, &home, l, &file);
        p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
        thread = p.got.rows.iter().find(|r| r.kind == "launch").and_then(|r| r.body["session"].as_str()).map(str::to_owned);
        q.call(stream::command(&format!("call_t1_{generation}"), PRINT));
        prompted(&mut p, &format!("act-t1-{generation}"), "print");
        let env = p.env.clone();
        gens.push((p.close(), env));
    }
    let (start, env1) = &gens[0];
    let (resume, env2) = &gens[1];
    let first = start.rows.iter().find(|r| r.kind == "launch").and_then(|r| r.body["session"].as_str()).unwrap_or_default().to_owned();
    case.point(judge_t1_up("start", start, None, Some("g-t1")));
    case.point(judge_t1_mode("start", start, "thread/start"));
    case.point(judge_t1_five("start", start, env1.vars()));
    case.point(judge_t1_up("resume", resume, Some(&first), None));
    case.point(judge_t1_mode("resume", resume, "thread/resume"));
    case.point(judge_t1_five("resume", resume, env2.vars()));
}

/// `resumed`: the thread a resume asked for, none for a start.
pub fn judge_t1_up(label: &str, g: &Got, resumed: Option<&str>, guide: Option<&str>) -> Point {
    let name = format!("T1 {label}: up on the thread Codex gave, with its model and version, the guide only for a start");
    let call = if resumed.is_some() { "thread/resume" } else { "thread/start" };
    let Some((_, Ok(reply))) = reply_to(g, call) else {
        return Point::new(name).trigger("Codex's reply that gives the thread", Seen::NotSeen(format!("no reply of success to {call}"))).part("-", Seen::NotSeen(String::new()));
    };
    let agent = reply_to(g, "initialize").and_then(|(_, r)| r.ok()).and_then(|r| r["userAgent"].as_str()).and_then(version_of);
    let row = g.rows.iter().find(|r| r.kind == "launch").map(|r| r.body.clone());
    let at = |k: &str| row.as_ref().map(|b| b.get(k).cloned().unwrap_or(Value::Null));
    let mut p = Point::new(name)
        .part("the launch row's session is the thread of the reply", Seen::eq(at("session"), reply.pointer("/thread/id").cloned().unwrap_or(Value::Null)))
        .part("its model is the reply's", Seen::eq(at("model"), reply.get("model").cloned().unwrap_or(Value::Null)))
        .part("its version is the handshake's", Seen::eq(at("version"), json!(agent)))
        .part("resumed", Seen::eq(at("resumed"), json!(resumed.is_some())))
        .part("its guide", Seen::eq(at("guide"), json!(guide)));
    if let Some(t) = resumed {
        p = p.part("the thread asked for", Seen::eq(at("session"), json!(t)));
    }
    p
}

pub fn judge_t1_mode(label: &str, g: &Got, call: &str) -> Point {
    let name = format!("T1 {label}: Codex reports the mode asked");
    match reply_to(g, call) {
        Some((_, Ok(r))) => Point::new(name)
            .part("approvalPolicy", Seen::eq(r["approvalPolicy"].as_str(), "on-request"))
            .part("approvalsReviewer", Seen::eq(r["approvalsReviewer"].as_str(), "auto_review")),
        _ => Point::new(name).trigger("Codex's reply", Seen::NotSeen(format!("no reply of success to {call}"))).part("-", Seen::NotSeen(String::new())),
    }
}

/// The tool's own output, from the command's completed item: the five as the adapter was made
/// with them, Codex's own folder allowed before the PATH (M19).
pub fn judge_t1_five(label: &str, g: &Got, env: &[(String, String)]) -> Point {
    let name = format!("T1 {label}: the tool's output has the five of the adapter's value");
    let done = g.frames.iter().find(|f| method(f) == "item/completed" && f.pointer("/params/item/type").and_then(Value::as_str) == Some("commandExecution"));
    let Some(out) = done.and_then(|f| f.pointer("/params/item/aggregatedOutput")).and_then(Value::as_str) else {
        return Point::new(name).trigger("the command's completed item", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
    };
    let mut p = Point::new(name);
    for (n, v) in env {
        let got = out.lines().find_map(|l| l.strip_prefix(&format!("{n}=")));
        let seen = if n == "PATH" { Seen::is(got.map(|g| g.ends_with(v.as_str())), format!("{got:?}")) } else { Seen::eq(got, v.as_str()) };
        p = p.part(n, seen);
    }
    p
}

/// T1, Real once (the given of F0's runs 6 and 7: a `config.toml` that selects a profile,
/// which 0.174.0 refuses at `thread/start`). Expected (5.1): the launch fails, its reason
/// Codex's message, whole; no launch row. Not triggered if this Codex takes the file. Red: a
/// reason of workriver's own in the place of Codex's.
pub fn t1_refused_start(case: &Case) {
    let (_s, home) = run_stream(case, stream::once(vec![]), "", "profile = \"measured\"", "[profiles.measured]\nmodel = \"gpt-6.2-sol\"\n");
    let file = home.root.join("output.sqlite");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &file);
    p.until(WINDOW, |g| g.ended || g.rows.iter().any(|r| r.kind == "launch"));
    let g = p.close();
    case.point(judge_t1_refused(&g));
}

pub fn judge_t1_refused(g: &Got) -> Point {
    let p = Point::new("T1 a refused start: the launch fails with Codex's message, whole");
    let words = match reply_to(g, "thread/start") {
        Some((_, Err(e))) => e["message"].as_str().map(str::to_owned).unwrap_or_else(|| e.to_string()),
        Some((_, Ok(_))) => return p.trigger("an error reply to thread/start", Seen::No("Codex started the thread".into())).part("-", Seen::NotSeen(String::new())),
        None => return p.trigger("an error reply to thread/start", Seen::NotSeen("no reply".into())).part("-", Seen::NotSeen(String::new())),
    };
    let notice = g.rows.iter().any(|r| r.kind == "notice" && r.body["level"] == "error" && r.body["text"] == words.as_str());
    p.trigger("an error reply to thread/start", Seen::Yes(words.clone()))
        .part("a notice row of Codex's message, whole", Seen::is(Some(notice), format!("{:?}", of_kind(g, "notice").iter().map(|r| &r.body).collect::<Vec<_>>())))
        .part("no launch row", Seen::is(Some(of_kind(g, "launch").is_empty()), ""))
        .part("the harness ended", Seen::is(Some(g.ended), ""))
}

// ---- T2 ----------------------------------------------------------------------------------

/// T2, Real once (M2's given). One message, which the model answers. Expected (5.2, decision
/// 180): the message ends once, `effect`, stated at the line of the model's first item, never
/// at the reply to its `turn/start` nor at its echo. Red: a result at the reply or the echo; a
/// second result; none.
pub fn t2_prompt_confirmed_at_the_first(case: &Case) {
    let (_s, home) = run_stream(case, stream::once(vec![stream::message("msg_t2", "hi")]), "", "", "");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    prompted(&mut p, "act-t2", "hello");
    let g = p.close();
    case.point(judge_t2(&g, "act-t2"));
    case.point(judge_order("T2", &g));
}

pub fn judge_t2(g: &Got, entry: &str) -> Point {
    let p = Point::new("T2 the message is effect once, at the model's first item, not at its reply or its echo");
    let item = g.frames.iter().position(|f| method(f) == "item/started" && f.pointer("/params/item/type").and_then(Value::as_str).is_some_and(|t| MODEL.contains(&t)));
    let Some(item) = item else {
        return p.trigger("an item of the model", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
    };
    let ended: Vec<(&Entry, usize)> = statements(g, entry).into_iter().filter(|(e, _)| matches!(e.state, EntryState::Ended { .. })).collect();
    p.trigger("an item of the model", Seen::Yes(String::new()))
        .part("ended once, effect", Seen::is(Some(ended.len() == 1 && matches!(ended[0].0.state, EntryState::Ended { result: EntryResult::Effect, .. })), format!("{ended:?}")))
        .part("stated at the model's first item", Seen::is(ended.first().map(|(_, at)| *at == item + 1), format!("the item at line {item}, {ended:?}")))
}

// ---- T13 --------------------------------------------------------------------------------

const T13: &str = "T13 a message the agent asked for goes into its running turn, and is effect once, at the model's first item after its echo";

/// T13, Real (M22's given, with two commands in one answer of the model). The agent asks and does
/// not wait, which is the model's output: the message that began the turn has its effect, so the
/// next one is not held behind it. The user's answer comes while the first command runs. Expected (5.3): it is written at
/// once and Codex takes it into that turn; the second command, which the model asked for before
/// it, is no evidence; it is `effect` once, at the model's first item after its echo, in the
/// span of the turn. Red: held for the turn's end; `effect` at the second command.
pub fn t13_a_message_asked_for_into_the_turn(case: &Case) {
    let q = stream::Queue::new();
    q.push(stream::items("resp_ask", vec![stream::function("call_q", "request_user_input_async", json!({"questions": crate::async_questions()}))]));
    q.push(stream::items("resp_two", vec![stream::command("call_1", "sleep 2; echo one"), stream::command("call_2", "echo two")]));
    q.push(stream::items("resp_next", vec![stream::message("msg_next", "blue it is")]));
    let (_s, home) = run_stream(case, q.script(), "", "", "");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    p.give(prompt("act-a", 1, "work"));
    p.needs("the question", |g| g.rows.iter().any(|r| r.kind == "message" && !r.body["questions"].is_null()));
    case.point(judge_asked(&p.got, "act-a"));
    p.needs("a command runs", |g| g.frames.iter().any(|f| method(f) == "item/started" && f.pointer("/params/item/type").and_then(Value::as_str) == Some("commandExecution")));
    p.give(asked_for("act-b", 2, 1, "blue"));
    p.needs("the turn ended", |g| g.rows.iter().any(|r| r.kind == "turn" && r.body["phase"] == "ended"));
    case.point(judge_t13(&p.close(), "act-b"));
}

const T13_ASKED: &str = "T13 the question itself is the effect of the message that began the turn";

/// What `got` holds up to the question's row.
pub fn judge_asked(g: &Got, entry: &str) -> Point {
    let states: Vec<_> = statements(g, entry).into_iter().map(|(e, _)| e.state.clone()).collect();
    let effect = matches!(states.last(), Some(EntryState::Ended { result: EntryResult::Effect, .. }));
    Point::new(T13_ASKED).part("effect by then", Seen::is((!states.is_empty()).then_some(effect), format!("{states:?}")))
}

/// An item of the model starts.
fn model_item(f: &Value) -> bool {
    method(f) == "item/started" && f.pointer("/params/item/type").and_then(Value::as_str).is_some_and(|t| MODEL.contains(&t))
}

pub fn judge_t13(g: &Got, entry: &str) -> Point {
    let p = Point::new(T13);
    let echo = g.frames.iter().position(|f| method(f) == "item/started" && f.pointer("/params/item/clientId").and_then(Value::as_str) == Some(entry));
    let Some(echo) = echo else {
        return p.trigger("its echo", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
    };
    let written = g.written.iter().zip(&g.at).find(|(w, _)| w.pointer("/params/clientUserMessageId").and_then(Value::as_str) == Some(entry)).map(|(_, at)| *at);
    let between = written.map(|w| g.frames[w..echo].iter().filter(|f| model_item(f)).count());
    let next = g.frames.iter().enumerate().skip(echo).find(|(_, f)| model_item(f)).map(|(i, _)| i);
    let ended: Vec<(&Entry, usize)> = statements(g, entry).into_iter().filter(|(e, _)| matches!(e.state, EntryState::Ended { .. })).collect();
    let turns = g.frames.iter().filter(|f| method(f) == "turn/started").count();
    p.trigger("its echo", Seen::Yes(format!("at line {echo}")))
        .trigger("an item of the model between its write and its echo", Seen::is(between.map(|n| n > 0), format!("{between:?}")))
        .part("one harness turn, one span", Seen::is(Some(turns == 1 && ended.first().is_some_and(|(e, _)| e.turn == Some(1))), format!("{turns} turns, {ended:?}")))
        .part("ended once, effect", Seen::is(Some(ended.len() == 1 && matches!(ended[0].0.state, EntryState::Ended { result: EntryResult::Effect, .. })), format!("{ended:?}")))
        .part("stated at the first item after the echo", Seen::is(next.zip(ended.first()).map(|(n, (_, at))| *at == n + 1), format!("the item at {next:?}, {ended:?}")))
}

// ---- T14 --------------------------------------------------------------------------------

/// What the scripted model gives for the summary: in a request, the thread was compacted before it.
const T14_SUMMARY: &str = "MEASURED-T14-SUMMARY";
const T14_GUIDE: &str = "MEASURED-T14-GUIDE: run workriver brief.";
const T14_LATE: &str = "T14 a turn that ended before the sentence: Codex refuses it, and the next message goes on as if nothing was written";

/// T14, Real (0.179.0), of a thread started and of one resumed. Codex compacts by itself once a
/// reply reports the limit's tokens: that of the message before, so before the turn's first
/// request; or that of a command, so between two commands of one turn. Expected (5.4): one
/// `turn/steer` at the item's end, naming its turn; a later request of that turn holds the
/// sentence. **Which one is no part of the point**: the first after the compaction may be under
/// way when the sentence is written, and the finding's words say whether it had it. The echo has
/// no id of ours and its frames are kept; the message takes effect once and no turn is added.
/// Then a turn whose end Codex has written before the product reads of the compaction. Red: the
/// sentence as a message of its own (`turn/start`); written for the item's start; written again
/// after the refusal.
pub fn t14_the_sentence_after_a_compaction(case: &Case) {
    let full = |item: Value| stream::items_with_input("resp_full", vec![item], 32767);
    let summary = || stream::items("resp_summary", vec![stream::message("msg_summary", T14_SUMMARY)]);
    let guide = || Some(Guide { hash: "g14".into(), text: T14_GUIDE.into() });
    for (resumed, between) in [(false, false), (false, true), (true, false), (true, true)] {
        let q = stream::Queue::new();
        let (s, home) = run_stream(case, q.script(), "", crate::COMPACT_TOP, "");
        let file = home.root.join("output.sqlite");
        let mut p = Product::start(case, &home, launch(case, &home, 1, None, guide()), &file);
        p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
        if resumed {
            prompted(&mut p, "act-t14-start", "hello");
            let thread = of_kind(&p.close(), "launch")[0].body["session"].as_str().unwrap_or_else(|| broken("no thread in the first generation")).to_owned();
            p = Product::start(case, &home, launch(case, &home, 2, Some(&thread), guide()), &file);
            p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
            // A resume Codex refuses falls back to a new thread (5.1), and proves nothing here.
            let up = &of_kind(&p.got, "launch")[0].body;
            if up["resumed"] != true || up["session"] != thread.as_str() {
                broken(format!("the second generation is not the thread {thread} resumed: {up}"));
            }
        }
        if between {
            q.push(full(stream::command("call_1", "true")));
        } else {
            q.push(full(stream::message("msg_full", "full")));
            prompted(&mut p, "act-t14-full", "go on");
        }
        q.push(summary());
        // Long enough for the sentence to be there when the command's output goes to the model.
        q.call(stream::command("call_2", "sleep 1"));
        let n = s.calls().len();
        prompted(&mut p, "act-t14", "work");
        case.point(judge_t14(resumed, between, &p.close(), &s.calls()[n..]));
    }
    let q = stream::Queue::new();
    let (s, home) = run_stream(case, q.script(), "", crate::COMPACT_TOP, "");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, guide()), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    q.push(full(stream::message("msg_full", "full")));
    prompted(&mut p, "act-t14-full", "go on");
    q.push(summary());
    p.give(prompt("act-t14", 2, "work"));
    // The turn's last request answered, and its end written: only then is a line of it read.
    if !s.wait_calls(3, super::STEP) {
        broken("the turn's own request after the summary's did not come");
    }
    std::thread::sleep(std::time::Duration::from_secs(1));
    p.needs("the turn ended", |g| of_kind(g, "turn").iter().filter(|r| r.body["phase"] == "ended").count() == 2);
    prompted(&mut p, "act-t14-next", "and then");
    case.point(judge_t14_late(&p.close(), &s.calls()));
}

fn t14(resumed: bool, between: bool) -> String {
    format!(
        "T14 a thread {}, compacted {}: one turn/steer of its turn, and a later request of the turn holds the sentence",
        if resumed { "resumed" } else { "started" },
        if between { "between two commands" } else { "before a turn's first request" }
    )
}

/// Whether the message `id` was begun and took effect, once each.
fn effect_once(g: &Got, id: &str) -> Seen {
    let st: Vec<_> = statements(g, id).into_iter().map(|(e, _)| e.state.clone()).collect();
    Seen::is(Some(matches!(st[..], [EntryState::Begun, EntryState::Ended { result: EntryResult::Effect, .. }])), format!("{st:?}"))
}

/// `calls`: the model's requests of the turn of `act-t14`.
pub fn judge_t14(resumed: bool, between: bool, g: &Got, calls: &[Value]) -> Point {
    let compactions: Vec<usize> = (0..g.frames.len()).filter(|&i| method(&g.frames[i]) == "item/completed" && g.frames[i].pointer("/params/item/type") == Some(&json!("contextCompaction"))).collect();
    let steers: Vec<(&Value, usize)> = g.written.iter().zip(&g.at).filter(|(w, _)| method(w) == "turn/steer").map(|(w, at)| (&w["params"], *at)).collect();
    let calls: Vec<String> = calls.iter().map(Value::to_string).collect();
    let after = calls.iter().position(|c| c.contains(T14_SUMMARY));
    let holds: Vec<bool> = calls.iter().map(|c| c.contains(COMPACTED)).collect();
    let echoes: Vec<usize> = (0..g.frames.len()).filter(|&i| method(&g.frames[i]).starts_with("item/") && g.frames[i].pointer("/params/item/type") == Some(&json!("userMessage")) && g.frames[i].to_string().contains(COMPACTED)).collect();
    let turns = |of: &str| g.frames.iter().filter(|f| method(f) == of).count();
    Point::new(t14(resumed, between))
        .trigger("one compaction", Seen::is(Some(compactions.len() == 1), format!("at {compactions:?}")))
        .part("one turn/steer, at the item's end, of its thread and turn", Seen::is(Some(matches!((&steers[..], &compactions[..]), ([(p, at)], [c]) if *at == c + 1 && p["threadId"] == g.frames[*c]["params"]["threadId"] && p["expectedTurnId"] == g.frames[*c]["params"]["turnId"])), format!("{steers:?}")))
        .part("the turn's own request after the summary's", Seen::eq(after, if between { 2 } else { 1 }))
        .part("the sentence in a later request", Seen::is(after.map(|i| holds[i..].contains(&true)), format!("{holds:?}")))
        .part("in none before it", Seen::is(after.map(|i| !holds[..i].contains(&true)), ""))
        .part("the guide in each request after it", Seen::is(after.map(|i| calls[i..].iter().all(|c| c.contains(T14_GUIDE))), ""))
        .part("its echo has no id, and its frames are kept", Seen::is((!echoes.is_empty()).then(|| echoes.iter().all(|&i| g.frames[i].pointer("/params/item/clientId").is_none_or(Value::is_null) && matches!(rows_of(g, i)[..], [r] if r.kind == "frame"))), format!("at {echoes:?}")))
        .part("effect once", effect_once(g, "act-t14"))
        .part("a turn for each message and none more", Seen::eq(Some(turns("turn/started")), g.written.iter().filter(|w| method(w) == "turn/start").count()))
        .note(format!("the first request after the compaction {} it", if after.is_some_and(|i| holds[i]) { "had" } else { "did not have" }))
}

/// `calls`: every request of the run.
pub fn judge_t14_late(g: &Got, calls: &[Value]) -> Point {
    let steers = g.written.iter().filter(|w| method(w) == "turn/steer").count();
    let reply = reply_to(g, "turn/steer").map(|(_, r)| r.map_err(|e| e["message"].as_str().unwrap_or_default()));
    Point::new(T14_LATE)
        .trigger("the turn had ended", Seen::is(reply.map(|r| r == Err("no active turn to steer")), format!("{reply:?}")))
        .part("written once", Seen::eq(Some(steers), 1))
        .part("in no request", Seen::is(Some(!calls.iter().any(|c| c.to_string().contains(COMPACTED))), format!("{} requests", calls.len())))
        .part("the message's effect", effect_once(g, "act-t14"))
        .part("the next one's", effect_once(g, "act-t14-next"))
        .part("nothing shown", Seen::is(Some(of_kind(g, "notice").is_empty()), ""))
}

// ---- T7 ---------------------------------------------------------------------------------

/// T7, Real (M12's given: the model's stream answers 429 `usage_limit_reached`; no account).
/// Expected (8.2): `unusable` `quota` at the usage error, before the turn's end; the adapter
/// reads nothing by itself; at the minute the case gives, one read, refused for want of an
/// account, which gives no `usable`: the note stands, so the next minute reads again. The
/// turn, of the frames of an empty failed turn only, is reverted (section 10). Red: `usable`
/// from a refused read; a read before the minute; the turn's end before `unusable`; a frame
/// of that turn counted as the model's (no revert).
pub fn t7_usage_limit(case: &Case) {
    let script: stream::Script = Box::new(|_c: &Call| Reply::Status(429, json!({"error": {"type": "usage_limit_reached", "message": "scripted quota", "resets_at": 1900000000, "plan_type": "plus"}})));
    let (_s, home) = run_stream(case, script, "", "", "");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    prompted(&mut p, "act-t7", "hello");
    // The turn fails at once and consists of the frames of an empty turn (section 10): it is
    // reverted, and the case cannot go on without the revert's reply.
    p.needs("the revert of the empty failed turn", |g| reply_to(g, "thread/revert").is_some());
    p.input(Input::Timer(Timer::Minute));
    p.until(WINDOW, |g| first_reply_to(g, "account/rateLimits/read").is_some());
    p.input(Input::Timer(Timer::Minute));
    let g = p.close();
    for pt in judge_t7(&g) {
        case.point(pt);
    }
    case.point(judge_order("T7", &g));
}

pub fn judge_t7(g: &Got) -> Vec<Point> {
    let unusable = g.rows.iter().find(|r| r.kind == "unusable");
    let end = g.rows.iter().find(|r| r.kind == "turn" && r.body["phase"] == "ended");
    let error = unusable.map(raw);
    let first = Point::new("T7 unusable quota before the turn's end, at the usage error")
        .part("an unusable row of quota, its frame the usage error", Seen::is(error.as_ref().map(|e| method(e) == "error" && e.pointer("/params/error/codexErrorInfo").and_then(Value::as_str) == Some("usageLimitExceeded") && unusable.is_some_and(|u| u.body["reason"] == "quota")), format!("{error:?}")))
        .part("before the turn's end", Seen::before(unusable.map(|r| r.seq as usize), end.map(|r| r.seq as usize)));
    let second = Point::new("T7 a refused read gives no usable, and the next minute reads again");
    let ended = g.frames.iter().position(|f| method(f) == "turn/completed");
    let second = match first_reply_to(g, "account/rateLimits/read") {
        None => second.trigger("a refused read", Seen::NotSeen("no reply".into())).part("-", Seen::NotSeen(String::new())),
        Some((_, Ok(_))) => second.trigger("a refused read", Seen::No("the read was answered".into())).part("-", Seen::NotSeen(String::new())),
        Some((i, Err(_))) => {
            let reads: Vec<usize> = g.written.iter().zip(&g.at).filter(|(w, _)| method(w) == "account/rateLimits/read").map(|(_, at)| *at).collect();
            second
                .trigger("a refused read", Seen::Yes(String::new()))
                .part("no usable row", Seen::is(Some(!g.rows.iter().any(|r| r.kind == "usable")), ""))
                .part("no read before the turn's end", Seen::is(ended.map(|e| reads.iter().all(|at| *at > e)), format!("reads after lines {reads:?}, the end at {ended:?}")))
                .part("a read again at the next minute", Seen::is(Some(reads.iter().any(|at| *at > i)), format!("reads after lines {reads:?}, the reply at {i}")))
        }
    };
    vec![first, second]
}

// ---- T8 ---------------------------------------------------------------------------------

const T8_G1: &str = "MEASURED-T8-GUIDE-ONE: run workriver brief.";
const T8_G2: &str = "MEASURED-T8-GUIDE-TWO: run workriver brief.";
const T8_P: [&str; 3] = ["MEASURED-T8-DELIVERY-1: whole.", "MEASURED-T8-DELIVERY-2: whole.", "MEASURED-T8-DELIVERY-3: whole."];

/// T8, Real (M10's given). A start with one guide and a prompt; then a generation that resumes
/// the thread with another guide, a prompt, and, after its echo, a further one. Read where the
/// scripted stream receives the model's requests. Expected (5.1): after the start the guide is
/// the developer message and the user message the text alone; after the resume the user
/// message is the new guide and then the delivery's text, once; the prompt after the echo
/// carries none. Red: the guide given at a resume as developer instructions alone, which reach
/// the model only after a compaction (M24); given again after its echo.
pub fn t8_guide_before_a_prompt(case: &Case) {
    let (s, home) = run_stream(case, stream::once(vec![]), "", "", "");
    let file = home.root.join("output.sqlite");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, Some(Guide { hash: "g1".into(), text: T8_G1.into() })), &file);
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    let thread = p.got.rows.iter().find(|r| r.kind == "launch").and_then(|r| r.body["session"].as_str()).map(str::to_owned);
    prompted(&mut p, "act-t8-1", T8_P[0]);
    p.close();
    let mut p = Product::start(case, &home, launch(case, &home, 2, thread.as_deref(), Some(Guide { hash: "g2".into(), text: T8_G2.into() })), &file);
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    prompted(&mut p, "act-t8-2", T8_P[1]);
    prompted(&mut p, "act-t8-3", T8_P[2]);
    p.close();
    for pt in judge_t8(&s.calls()) {
        case.point(pt);
    }
}

pub fn judge_t8(calls: &[Value]) -> Vec<Point> {
    let texts = |body: &Value, role: &str| Call { n: 0, body: body.clone() }.texts(role);
    let with = |p: &str| calls.iter().find(|c| texts(c, "user").iter().any(|t| t.contains(p)));
    let count = |c: &Value, f: &dyn Fn(&str) -> bool| texts(c, "user").iter().filter(|t| f(t)).count();
    let missing = |name: &str| Point::new(name).trigger("the model's request of the delivery", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
    let a = "T8 after a start: the user message is the delivery's text, the guide a developer message";
    let a = match with(T8_P[0]) {
        None => missing(a),
        Some(c) => Point::new(a)
            .part("the text, whole, once", Seen::is(Some(count(c, &|t| t == T8_P[0]) == 1 && count(c, &|t| t.contains(T8_P[0])) == 1), format!("{:?}", texts(c, "user"))))
            .part("no guide in a user message", Seen::is(Some(count(c, &|t| t.contains(T8_G1)) == 0), ""))
            .part("the guide a developer message", Seen::is(Some(texts(c, "developer").iter().any(|t| t.contains(T8_G1))), "")),
    };
    let b = "T8 after a resume: the user message is the new guide and then the delivery's text, once";
    let want = format!("{T8_G2}\n\n{}", T8_P[1]);
    let b = match with(T8_P[1]) {
        None => missing(b),
        Some(c) => Point::new(b).part("the guide, then the text, once", Seen::is(Some(count(c, &|t| t == want) == 1 && count(c, &|t| t.contains(T8_P[1])) == 1), format!("{:?}", texts(c, "user")))),
    };
    let d = "T8 the prompt after its echo carries no guide";
    let d = match with(T8_P[2]) {
        None => missing(d),
        Some(c) => Point::new(d)
            .part("the text alone, once", Seen::is(Some(count(c, &|t| t == T8_P[2]) == 1), format!("{:?}", texts(c, "user"))))
            .part("the guide only in the earlier message", Seen::is(Some(count(c, &|t| t.contains(T8_G2)) == 1), "")),
    };
    vec![a, b, d]
}

// ---- T9 ---------------------------------------------------------------------------------

/// The streamed deltas (M3's methods).
const DELTAS: &[&str] = &["item/agentMessage/delta", "item/plan/delta", "item/reasoning/summaryTextDelta", "item/reasoning/textDelta", "item/commandExecution/outputDelta", "item/fileChange/outputDelta"];

/// T9, Real (M3's given): a streamed agent message, a streamed reasoning, and a command whose
/// output streams. Expected (4.1, 4.3): every line the binary sent is the frame of exactly one
/// row, but a delta, which is of none; the completed message and reasoning are rows with their
/// text; a command's `tool` rows have no `pid`, the completed one the whole output; its `delta`
/// rows are its output deltas (which lack the chunk M3 found in no delta). Red: a delta that
/// keeps its frame; a frame in two rows; a `pid` taken from `processId`.
pub fn t9_items_as_rows(case: &Case) {
    let q = stream::Queue::new();
    let (_s, home) = run_stream(case, q.script(), "", "", "");
    let mut p = Product::start(case, &home, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    p.needs("up", |g| g.rows.iter().any(|r| r.kind == "launch"));
    let ev = stream::Step::Event;
    let parts = ["Strea", "med wörd", "s ✓ ", "end."];
    let whole: String = parts.concat();
    let mut steps = vec![stream::created("resp_msg"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "role": "assistant", "id": "msg_s", "status": "in_progress", "content": []}}))];
    for d in parts {
        steps.push(ev(json!({"type": "response.output_text.delta", "item_id": "msg_s", "output_index": 0, "content_index": 0, "delta": d})));
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": stream::message("msg_s", &whole)})));
    steps.push(stream::completed("resp_msg"));
    q.push(Reply::Sse(steps));
    let mut steps = vec![stream::created("resp_rs"), ev(json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "reasoning", "id": "rs_s", "summary": []}})), ev(json!({"type": "response.reasoning_summary_part.added", "item_id": "rs_s", "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": ""}}))];
    for d in parts {
        steps.push(ev(json!({"type": "response.reasoning_summary_text.delta", "item_id": "rs_s", "output_index": 0, "summary_index": 0, "delta": d})));
    }
    steps.push(ev(json!({"type": "response.output_item.done", "output_index": 0, "item": {"type": "reasoning", "id": "rs_s", "summary": [{"type": "summary_text", "text": whole}], "content": []}})));
    steps.extend(stream::item_steps(1, &stream::message("msg_after_rs", "done")));
    steps.push(stream::completed("resp_rs"));
    q.push(Reply::Sse(steps));
    prompted(&mut p, "act-t9-msg", "message");
    prompted(&mut p, "act-t9-rs", "reasoning");
    q.call(stream::command("call_t9", "for i in 1 2 3; do echo \"line $i ✓\"; sleep 0.2; done; printf 'end'"));
    prompted(&mut p, "act-t9-cmd", "command");
    for pt in judge_t9(&p.close()) {
        case.point(pt);
    }
}

pub fn judge_t9(g: &Got) -> Vec<Point> {
    // Every line: one row of it, none for a delta.
    let mut wrong = Vec::new();
    for (i, f) in g.frames.iter().enumerate() {
        let n = rows_of(g, i).len();
        let want = usize::from(!DELTAS.contains(&method(f)));
        if n != want {
            wrong.push(format!("line {i} ({}): {n} rows", method(f)));
        }
    }
    let one = Point::new("T9 each line the binary sent is the frame of one row, a delta of none").part("every line", Seen::is(Some(wrong.is_empty() && !g.frames.is_empty()), format!("{wrong:?}")));
    // The completed message and reasoning.
    let completed: Vec<&Value> = g.frames.iter().filter(|f| method(f) == "item/completed").map(|f| &f["params"]["item"]).collect();
    let mut texts = Vec::new();
    for it in completed.iter().filter(|i| matches!(i["type"].as_str(), Some("agentMessage" | "reasoning"))) {
        let (kind, text) = match it["type"].as_str() {
            Some("agentMessage") => ("message", it["text"].as_str().unwrap_or_default().to_owned()),
            _ => ("reasoning", it["summary"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<String>()),
        };
        texts.push(g.rows.iter().any(|r| r.kind == kind && r.body["item"] == it["id"] && r.body["text"] == text.as_str()));
    }
    let two = Point::new("T9 the completed message and reasoning are rows with their text");
    let two = if texts.len() < 2 { two.trigger("a completed message and a reasoning", Seen::NotSeen(format!("{}", texts.len()))).part("-", Seen::NotSeen(String::new())) } else { two.part("each", Seen::is(Some(texts.iter().all(|t| *t)), format!("{texts:?}"))) };
    // The command.
    let cmd = completed.iter().find(|i| i["type"] == "commandExecution");
    let tools = of_kind(g, "tool");
    let three = Point::new("T9 a command's tool rows have no pid, the completed one the whole output");
    let four = Point::new("T9 a command's delta rows are its output deltas");
    let Some(cmd) = cmd else {
        let none = |p: Point| p.trigger("the command's completed item", Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()));
        return vec![one, two, none(three), none(four)];
    };
    let id = &cmd["id"];
    let rows: Vec<&&Row> = tools.iter().filter(|r| &r.body["item"] == id).collect();
    let done = rows.iter().find(|r| r.body["phase"] == "completed");
    let three = three
        .part("no pid in any tool row", Seen::is(Some(!tools.iter().any(|r| r.body.get("pid").is_some())), ""))
        .part("the completed row has the whole output", Seen::eq(done.map(|r| r.body["output"].clone()), cmd["aggregatedOutput"].clone()));
    let deltas: String = g.frames.iter().filter(|f| method(f) == "item/commandExecution/outputDelta" && &f["params"]["itemId"] == id).filter_map(|f| f["params"]["delta"].as_str()).collect();
    let rows: String = of_kind(g, "delta").iter().filter(|r| &r.body["item"] == id).filter_map(|r| r.body["text"].as_str()).collect();
    let four = four.part("the same text", Seen::is(Some(!deltas.is_empty() && rows == deltas), format!("{} and {} bytes", rows.len(), deltas.len())));
    vec![one, two, three, four]
}

// ---- the counter rows -------------------------------------------------------------------

/// For each point of these cases: what a product that breaks its rule would have made, which
/// the same judge must give another verdict.
pub fn counters() -> Vec<crate::Counter> {
    use Verdict::{NotFound, NotTriggered, Unknown};
    let mut out = Vec::new();
    let mut row = |case: &'static str, point: &str, what: &str, measured: Verdict, changed: Verdict, becomes: Verdict| out.push(crate::row(case, point, what, measured, changed, becomes));

    // T1: a start and a resume.
    let agent = json!({"id": 1, "result": {"userAgent": "x/0.174.0 (y)"}});
    let reply = |id: u64, thread: &str| json!({"id": id, "result": {"thread": {"id": thread}, "model": "m", "approvalPolicy": "on-request", "approvalsReviewer": "auto_review"}});
    let launch_row = |session: &str, resumed: bool, guide: Option<&str>| {
        let mut b = json!({"session": session, "model": "m", "version": "0.174.0", "resumed": resumed});
        if let Some(g) = guide {
            b["guide"] = json!(g);
        }
        made_row(5, "launch", b, None)
    };
    let written = |call: &str| vec![json!({"id": 1, "method": "initialize"}), json!({"id": 2, "method": call})];
    let up = |call: &str, thread: &str, row: Row| made(vec![agent.clone(), reply(2, thread)], written(call), vec![row], vec![], false);
    let n = "T1 start: up on the thread Codex gave, with its model and version, the guide only for a start";
    let v = |g: &Got| judge_t1_up("start", g, None, Some("g")).verdict();
    let base = v(&up("thread/start", "th", launch_row("th", false, Some("g"))));
    row("t1", n, "the row on another thread", base, v(&up("thread/start", "th", launch_row("th2", false, Some("g")))), NotFound);
    row("t1", n, "the row without the guide", base, v(&up("thread/start", "th", launch_row("th", false, None))), NotFound);
    row("t1", n, "no reply", base, v(&made(vec![agent.clone()], written("thread/start"), vec![], vec![], false)), Unknown);
    let n = "T1 resume: up on the thread Codex gave, with its model and version, the guide only for a start".to_owned();
    let v = |g: &Got| judge_t1_up("resume", g, Some("th"), None).verdict();
    let base = v(&up("thread/resume", "th", launch_row("th", true, None)));
    row("t1", &n, "a guide reported of the resumed session", base, v(&up("thread/resume", "th", launch_row("th", true, Some("g")))), NotFound);
    row("t1", &n, "up on another thread, not resumed", base, v(&up("thread/resume", "th2", launch_row("th2", false, None))), NotFound);
    for (label, call) in [("start", "thread/start"), ("resume", "thread/resume")] {
        let n = format!("T1 {label}: Codex reports the mode asked");
        let v = |r: Value| judge_t1_mode(label, &made(vec![r], vec![json!({"id": 2, "method": call})], vec![], vec![], false), call).verdict();
        let base = v(reply(2, "th"));
        row("t1", &n, "another reviewer", base, v(json!({"id": 2, "result": {"approvalPolicy": "on-request", "approvalsReviewer": "user"}})), NotFound);
        row("t1", &n, "an error reply", base, v(json!({"id": 2, "error": {"message": "x"}})), Unknown);
        let n = format!("T1 {label}: the tool's output has the five of the adapter's value");
        let env = environment(1);
        let out = |o: &str| made(vec![json!({"method": "item/completed", "params": {"item": {"type": "commandExecution", "aggregatedOutput": o}}})], vec![], vec![], vec![], false);
        let five: String = env.vars().iter().map(|(k, v)| if k == "PATH" { format!("PATH=/codex/own:{v}\n") } else { format!("{k}={v}\n") }).collect();
        let v = |g: &Got| judge_t1_five(label, g, env.vars()).verdict();
        let base = v(&out(&five));
        row("t1", &n, "the token lost", base, v(&out(&five.replace(super::rig::TOKEN, ""))), NotFound);
        row("t1", &n, "the PATH of the user's file", base, v(&out(&five.replace("/nonexistent/sidecar-dir:", ""))), NotFound);
        row("t1", &n, "no command", base, v(&made(vec![], vec![], vec![], vec![], false)), Unknown);
    }
    let n = "T1 a refused start: the launch fails with Codex's message, whole";
    let refused = |text: &str, launch: bool, ended: bool| {
        let mut rows = vec![made_row(3, "notice", json!({"text": text, "level": "error"}), None)];
        if launch {
            rows.push(made_row(4, "launch", json!({}), None));
        }
        made(vec![json!({"id": 2, "error": {"code": -32600, "message": "codex's words"}})], written("thread/start"), rows, vec![], ended)
    };
    let base = judge_t1_refused(&refused("codex's words", false, true)).verdict();
    row("t1", n, "a reason of workriver's own", base, judge_t1_refused(&refused("the harness failed", false, true)).verdict(), NotFound);
    row("t1", n, "the harness not ended", base, judge_t1_refused(&refused("codex's words", false, false)).verdict(), NotFound);
    row("t1", n, "Codex took the file", base, judge_t1_refused(&made(vec![reply(2, "th")], written("thread/start"), vec![], vec![], false)).verdict(), NotTriggered);

    // T2.
    let n = "T2 the message is effect once, at the model's first item, not at its reply or its echo";
    let turn_reply = json!({"id": 3, "result": {"turn": {"id": "t"}}});
    let echo = json!({"method": "item/started", "params": {"item": {"type": "userMessage", "clientId": "a"}}});
    let first = json!({"method": "item/started", "params": {"item": {"type": "agentMessage", "id": "m"}}});
    let stated = |result: Option<EntryResult>| ToDaemon::Entry(Entry { id: "a".into(), state: result.map_or(EntryState::Begun, |result| EntryState::Ended { result, reason: None }), generation: Some(1), turn: Some(1) });
    let g = |ends: Vec<(EntryResult, usize)>, item: bool| {
        let mut frames = vec![turn_reply.clone(), echo.clone()];
        if item {
            frames.push(first.clone());
        }
        let mut g = made(frames, vec![json!({"id": 3, "method": "turn/start"})], vec![], vec![stated(None)], false);
        for (r, at) in ends {
            g.sent.push(stated(Some(r)));
            g.sent_at.push(at);
        }
        g
    };
    let base = judge_t2(&g(vec![(EntryResult::Effect, 3)], true), "a").verdict();
    row("t2", n, "the result at the echo", base, judge_t2(&g(vec![(EntryResult::Effect, 2)], true), "a").verdict(), NotFound);
    row("t2", n, "the result at the reply", base, judge_t2(&g(vec![(EntryResult::Effect, 1)], true), "a").verdict(), NotFound);
    row("t2", n, "a second result", base, judge_t2(&g(vec![(EntryResult::Effect, 3), (EntryResult::Effect, 3)], true), "a").verdict(), NotFound);
    // T13: the state of the turn's own message at the question.
    let v = |sent: Vec<ToDaemon>| judge_asked(&made(vec![], vec![], vec![], sent, false), "a").verdict();
    let base_t13 = v(vec![stated(None), stated(Some(EntryResult::Effect))]);
    row("t13", T13_ASKED, "still begun at the question", base_t13, v(vec![stated(None)]), NotFound);
    row("t13", T13_ASKED, "nothing stated", base_t13, v(vec![]), Unknown);
    // Two commands of one answer, the message written after the first.
    let cmd = |id: &str| json!({"method": "item/started", "params": {"item": {"type": "commandExecution", "id": id}}});
    let v = |echoed: bool, turns: usize, ends: &[usize]| {
        let mut frames = vec![json!({"method": "turn/started"}); turns];
        frames.extend([cmd("1"), cmd("2")]);
        if echoed {
            frames.push(echo.clone());
        }
        frames.push(first.clone());
        let mut g = made(frames, vec![json!({"params": {"clientUserMessageId": "a"}})], vec![], vec![stated(None)], false);
        g.at = vec![turns + 1];
        for at in ends {
            g.sent.push(stated(Some(EntryResult::Effect)));
            g.sent_at.push(*at);
        }
        judge_t13(&g, "a").verdict()
    };
    let base_t13 = v(true, 1, &[5]);
    row("t13", T13, "the result at an item before its echo", base_t13, v(true, 1, &[3]), NotFound);
    row("t13", T13, "a turn of its own", base_t13, v(true, 2, &[6]), NotFound);
    row("t13", T13, "a second result", base_t13, v(true, 1, &[5, 5]), NotFound);
    row("t13", T13, "no echo", base_t13, v(false, 1, &[4]), Unknown);

    // T14.
    let cc = json!({"method": "item/completed", "params": {"threadId": "th", "turnId": "t", "item": {"type": "contextCompaction", "id": "cc"}}});
    let echoed = |id: Value| json!({"method": "item/completed", "params": {"threadId": "th", "turnId": "t", "item": {"type": "userMessage", "clientId": id, "content": [{"type": "text", "text": COMPACTED}]}}});
    let begun_and = |id: &str, result: EntryResult| {
        let of = |state: EntryState| ToDaemon::Entry(Entry { id: id.into(), state, generation: Some(1), turn: Some(1) });
        vec![of(EntryState::Begun), of(EntryState::Ended { result, reason: None })]
    };
    let steer = |turn: &str| json!({"id": 4, "method": "turn/steer", "params": {"threadId": "th", "expectedTurnId": turn}});
    let start = json!({"id": 3, "method": "turn/start"});
    // The steers, each with the lines read before it; the echo's id and its row's kind; the turns.
    let t14_got = |steers: &[(&str, usize)], id: Value, kind: &str, turns: usize, result: EntryResult| {
        let mut frames = vec![json!({"method": "turn/started"}), cc.clone(), echoed(id)];
        let rows = vec![made_row(3, kind, json!({}), Some(&frames[2]))];
        frames.extend(vec![json!({"method": "turn/started"}); turns - 1]);
        let written = [start.clone()].into_iter().chain(steers.iter().map(|(t, _)| steer(t))).collect();
        let mut g = made(frames, written, rows, begun_and("act-t14", result), false);
        g.at = [0].into_iter().chain(steers.iter().map(|(_, at)| *at)).collect();
        g
    };
    let ok = || t14_got(&[("t", 2)], Value::Null, "frame", 1, EntryResult::Effect);
    for (resumed, between) in [(false, false), (false, true), (true, false), (true, true)] {
        let n = t14(resumed, between);
        let first = vec![json!("before"); if between { 2 } else { 1 }];
        let calls = |own: &str, last: &str| [first.clone(), vec![json!(format!("{T14_SUMMARY} {T14_GUIDE} {own}")), json!(format!("{T14_SUMMARY} {last}"))]].concat();
        let told = format!("{T14_GUIDE} {COMPACTED}");
        let v = |g: &Got, calls: &[Value]| judge_t14(resumed, between, g, calls).verdict();
        let base = v(&ok(), &calls("", &told));
        assert_eq!(base, v(&ok(), &calls(COMPACTED, &told)), "no order is claimed");
        row("t14", &n, "in no request", base, v(&ok(), &calls("", T14_GUIDE)), NotFound);
        row("t14", &n, "in the request for the summary", base, v(&ok(), &[vec![json!(COMPACTED)], calls("", &told)[1..].to_vec()].concat()), NotFound);
        row("t14", &n, "the guide lost", base, v(&ok(), &calls("", COMPACTED)), NotFound);
        row("t14", &n, "no request after the summary's", base, v(&ok(), &first), Unknown);
        for (what, steers) in [("none written", vec![]), ("two written", vec![("t", 2), ("t", 2)]), ("of another turn", vec![("t8", 2)]), ("written before the item's end", vec![("t", 1)])] {
            row("t14", &n, what, base, v(&t14_got(&steers, Value::Null, "frame", 1, EntryResult::Effect), &calls("", &told)), NotFound);
        }
        row("t14", &n, "an echo with an id", base, v(&t14_got(&[("t", 2)], json!("x"), "frame", 1, EntryResult::Effect), &calls("", &told)), NotFound);
        row("t14", &n, "the echo an output row", base, v(&t14_got(&[("t", 2)], Value::Null, "message", 1, EntryResult::Effect), &calls("", &told)), NotFound);
        row("t14", &n, "a turn of its own", base, v(&t14_got(&[("t", 2)], Value::Null, "frame", 2, EntryResult::Effect), &calls("", &told)), NotFound);
        row("t14", &n, "the message unknown", base, v(&t14_got(&[("t", 2)], Value::Null, "frame", 1, EntryResult::Unknown), &calls("", &told)), NotFound);
        let mut none = ok();
        none.frames.remove(1);
        row("t14", &n, "no compaction", base, v(&none, &calls("", &told)), NotTriggered);
    }
    let late = |reply: Value, steers: usize, next: EntryResult, notice: bool| {
        let written = [start.clone()].into_iter().chain(vec![steer("t"); steers]).collect();
        let rows = if notice { vec![made_row(1, "notice", json!({}), None)] } else { vec![] };
        made(vec![reply], written, rows, [begun_and("act-t14", EntryResult::Effect), begun_and("act-t14-next", next)].concat(), false)
    };
    let refusal = || json!({"id": 4, "error": {"message": "no active turn to steer"}});
    let v = |g: &Got, call: &str| judge_t14_late(g, &[json!(call)]).verdict();
    let base = v(&late(refusal(), 1, EntryResult::Effect, false), "x");
    row("t14", T14_LATE, "written again", base, v(&late(refusal(), 2, EntryResult::Effect, false), "x"), NotFound);
    row("t14", T14_LATE, "in the next turn", base, v(&late(refusal(), 1, EntryResult::Effect, false), COMPACTED), NotFound);
    row("t14", T14_LATE, "the next message unknown", base, v(&late(refusal(), 1, EntryResult::Unknown, false), "x"), NotFound);
    row("t14", T14_LATE, "the refusal shown", base, v(&late(refusal(), 1, EntryResult::Effect, true), "x"), NotFound);
    row("t14", T14_LATE, "taken", base, v(&late(json!({"id": 4, "result": {"turnId": "t"}}), 1, EntryResult::Effect, false), "x"), NotTriggered);

    row("t2", n, "no item of the model", base, judge_t2(&g(vec![], false), "a").verdict(), Unknown);

    // The order of the prompt's turn, in T2 and T7: the lines as 0.174.0 sent them, then each
    // of them moved before the one it follows.
    let turn_started = json!({"method": "turn/started", "params": {"turn": {"id": "t"}}});
    let echo_of = |m: &str| json!({"method": m, "params": {"turnId": "t", "item": {"type": "userMessage", "clientId": "a"}}});
    let turn_completed = json!({"method": "turn/completed", "params": {"turn": {"id": "t", "status": "completed"}}});
    let measured = vec![turn_reply.clone(), turn_started.clone(), echo_of("item/started"), echo_of("item/completed"), turn_completed.clone()];
    let moved = |from: usize, to: usize| {
        let mut f = measured.clone();
        let line = f.remove(from);
        f.insert(to, line);
        f
    };
    let other_turn = |f: Vec<Value>| f.into_iter().map(|f| if method(&f) == "turn/completed" { json!({"method": "turn/completed", "params": {"turn": {"id": "t9"}}}) } else { f }).collect::<Vec<_>>();
    for (case, label) in [("t2", "T2"), ("t7", "T7")] {
        let n = format!("{label} the prompt's turn as Codex orders it: the reply to turn/start, turn/started, the echo, turn/completed");
        let v = |frames: Vec<Value>| judge_order(label, &made(frames, vec![json!({"id": 3, "method": "turn/start"})], vec![], vec![], false)).verdict();
        let base = v(measured.clone());
        row(case, &n, "turn/started before the reply", base, v(moved(1, 0)), NotFound);
        row(case, &n, "the echo before turn/started", base, v(moved(2, 1)), NotFound);
        row(case, &n, "turn/completed before the echo", base, v(moved(4, 2)), NotFound);
        row(case, &n, "turn/completed of another turn only", base, v(other_turn(measured.clone())), Unknown);
        row(case, &n, "no reply to turn/start", base, v(measured[1..].to_vec()), Unknown);
    }

    // T7.
    let err = json!({"method": "error", "params": {"error": {"codexErrorInfo": "usageLimitExceeded"}}});
    let end = json!({"method": "turn/completed", "params": {"turn": {"id": "t", "status": "failed"}}});
    let refused_read = json!({"id": 4, "error": {"message": "codex account authentication required to read rate limits"}});
    // Lines: the error (0), the turn's end (1), the read's reply (2). Reads at the minute after
    // the end (`at` 2) and at the next one after the reply (`at` 3).
    let t7 = |unusable_seq: u64, usable: bool, read: &Value, reads: Vec<usize>| {
        let mut rows = vec![made_row(unusable_seq, "unusable", json!({"reason": "quota"}), Some(&err)), made_row(6, "turn", json!({"phase": "ended"}), Some(&end)), made_row(7, "frame", json!({}), Some(read))];
        if usable {
            rows.push(made_row(8, "usable", json!({}), None));
        }
        let written: Vec<Value> = (0..reads.len()).map(|n| json!({"id": 4 + n, "method": "account/rateLimits/read"})).collect();
        let mut g = made(vec![err.clone(), end.clone(), read.clone()], written, rows, vec![], false);
        g.at = reads;
        g
    };
    let pts = |g: &Got| judge_t7(g).into_iter().map(|p| p.verdict()).collect::<Vec<_>>();
    let base = pts(&t7(5, false, &refused_read, vec![2, 3]));
    let n = "T7 unusable quota before the turn's end, at the usage error";
    row("t7", n, "the turn's end first", base[0], pts(&t7(9, false, &refused_read, vec![2, 3]))[0], NotFound);
    let n = "T7 a refused read gives no usable, and the next minute reads again";
    row("t7", n, "usable at a refused read", base[1], pts(&t7(5, true, &refused_read, vec![2, 3]))[1], NotFound);
    row("t7", n, "a read at the error", base[1], pts(&t7(5, false, &refused_read, vec![1, 2, 3]))[1], NotFound);
    row("t7", n, "no read at the next minute", base[1], pts(&t7(5, false, &refused_read, vec![2]))[1], NotFound);
    row("t7", n, "the read answered", base[1], pts(&t7(5, false, &json!({"id": 4, "result": {}}), vec![2, 3]))[1], NotTriggered);

    // T8.
    let msg = |role: &str, t: &str| json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": t}]});
    let call = |items: Vec<Value>| json!({"input": items});
    let two = format!("{T8_G2}\n\n{}", T8_P[1]);
    let calls = |first_user: &str, second_user: &str, third_guide: bool| {
        vec![
            call(vec![msg("developer", T8_G1), msg("user", first_user)]),
            call(vec![msg("developer", T8_G1), msg("user", T8_P[0]), msg("user", second_user)]),
            call(vec![msg("developer", T8_G1), msg("user", T8_P[0]), msg("user", second_user), msg("user", &if third_guide { format!("{T8_G2}\n\n{}", T8_P[2]) } else { T8_P[2].to_owned() })]),
        ]
    };
    let pts = |c: Vec<Value>| judge_t8(&c).into_iter().map(|p| p.verdict()).collect::<Vec<_>>();
    let base = pts(calls(T8_P[0], &two, false));
    row("t8", "T8 after a start: the user message is the delivery's text, the guide a developer message", "the guide in the user message", base[0], pts(calls(&format!("{T8_G1}\n\n{}", T8_P[0]), &two, false))[0], NotFound);
    row("t8", "T8 after a resume: the user message is the new guide and then the delivery's text, once", "the text alone", base[1], pts(calls(T8_P[0], T8_P[1], false))[1], NotFound);
    row("t8", "T8 the prompt after its echo carries no guide", "the guide again", base[2], pts(calls(T8_P[0], &two, true))[2], NotFound);
    row("t8", "T8 the prompt after its echo carries no guide", "no such request", base[2], pts(vec![])[2], Unknown);

    // T9.
    let delta = json!({"method": "item/commandExecution/outputDelta", "params": {"itemId": "c", "delta": "b"}});
    let done = json!({"method": "item/completed", "params": {"item": {"type": "commandExecution", "id": "c", "aggregatedOutput": "ab"}}});
    let msg_done = json!({"method": "item/completed", "params": {"item": {"type": "agentMessage", "id": "m", "text": "hi"}}});
    let rs_done = json!({"method": "item/completed", "params": {"item": {"type": "reasoning", "id": "r", "summary": ["so"]}}});
    let t9 = |delta_raw: bool, pid: bool, msg_text: &str, delta_text: &str| {
        let mut tool = json!({"item": "c", "phase": "completed", "output": "ab"});
        if pid {
            tool["pid"] = json!(1);
        }
        let rows = vec![
            made_row(1, "delta", json!({"item": "c", "text": delta_text}), delta_raw.then_some(&delta)),
            made_row(2, "tool", tool, Some(&done)),
            made_row(3, "message", json!({"item": "m", "text": msg_text}), Some(&msg_done)),
            made_row(4, "reasoning", json!({"item": "r", "text": "so"}), Some(&rs_done)),
        ];
        made(vec![delta.clone(), done.clone(), msg_done.clone(), rs_done.clone()], vec![], rows, vec![], false)
    };
    let pts = |g: &Got| judge_t9(g).into_iter().map(|p| p.verdict()).collect::<Vec<_>>();
    let base = pts(&t9(false, false, "hi", "b"));
    row("t9", "T9 each line the binary sent is the frame of one row, a delta of none", "a delta that keeps its frame", base[0], pts(&t9(true, false, "hi", "b"))[0], NotFound);
    row("t9", "T9 the completed message and reasoning are rows with their text", "another text", base[1], pts(&t9(false, false, "h", "b"))[1], NotFound);
    row("t9", "T9 a command's tool rows have no pid, the completed one the whole output", "a pid from processId", base[2], pts(&t9(false, true, "hi", "b"))[2], NotFound);
    row("t9", "T9 a command's delta rows are its output deltas", "a delta row of another text", base[3], pts(&t9(false, false, "hi", "x"))[3], NotFound);

    out
}
