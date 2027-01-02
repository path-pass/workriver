//! The Real cases of the product (sidecar.md 5B): the Claude adapter from the adapters' table
//! and the real core on the real binary ([`super::rig`]), against the scripted stream. A point's
//! verdict is computed, as every case's, from what the binary sent and what the product made of
//! exactly those lines (rows whose frame is that line, statements to the daemon, writes): found
//! when the product did what its rule says, not found when it did otherwise, unknown when what
//! it is about was not seen. Each point has counter rows in `every_case_can_fail`: the same
//! judge, given what a product that breaks its rule would have made.

use std::time::Duration;

use serde_json::{Value, json};
use workriver_sidecar::adapter::COMPACTED;
use workriver_sidecar::file::Row;
use workriver_sidecar::launch::Guide;
use workriver_sidecar::protocol::{Entry, EntryResult, EntryState, ToDaemon};
use workriver_sidecar::testing::{answer, prompt, stop, word};

use super::home::{GUIDE, Home};
use super::point::{Point, Seen, broken};
use super::rig::{Got, Product, launch};
use super::stream::{self, Block, Call, Queue, Reply, Step, Stream, bash, says, text, tool};
use super::{Case, STEP, Verdict};

// ---- what the judges share --------------------------------------------------------------

fn ty(f: &Value) -> &str {
    f.get("type").and_then(Value::as_str).unwrap_or("")
}

/// The rows whose frame is `f`.
fn rows_of<'a>(g: &'a Got, f: &Value) -> Vec<&'a Row> {
    g.rows.iter().filter(|r| r.raw.as_deref().and_then(|b| serde_json::from_slice::<Value>(b).ok()).as_ref() == Some(f)).collect()
}

/// The words of the statements sent of entry `id`, in order.
fn states(g: &Got, id: &str) -> Vec<String> {
    g.sent
        .iter()
        .filter_map(|f| match f {
            ToDaemon::Entry(e) if e.id == id => Some(word(e)),
            _ => None,
        })
        .collect()
}

/// The UUID the product wrote with its `n`th prompt.
fn uuid_of(g: &Got, n: usize) -> Option<&str> {
    g.prompts().get(n).and_then(|p| p["uuid"].as_str())
}

/// The arguments of the command the product started the binary with.
fn args(g: &Got) -> Vec<String> {
    g.command.as_ref().map(|c| c.args.iter().map(|a| a.to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The binary's success answer to our `initialize`.
fn hello(g: &Got) -> Option<&Value> {
    let id = g.written.iter().find(|w| ty(w) == "control_request" && w["request"]["subtype"] == "initialize")?["request_id"].clone();
    g.frames.iter().find(|f| ty(f) == "control_response" && f["response"]["request_id"] == id && f["response"]["subtype"] == "success").map(|f| &f["response"]["response"])
}

fn launch_row(g: &Got) -> Option<&Value> {
    g.rows("launch").into_iter().next().map(|r| &r.body)
}

/// The turn's end the `result` frame `f` made: the `turn` row of that line, which holds the
/// frame unless a row before it of the same line does (a notice).
fn end_of<'a>(g: &'a Got, f: &Value) -> Option<&'a Value> {
    let first = rows_of(g, f).first()?.seq;
    g.rows.iter().skip_while(|r| r.seq != first).take_while(|r| r.seq == first || r.raw.is_none()).find(|r| r.kind == "turn" && r.body["phase"] == "ended").map(|r| &r.body)
}

fn last_result(g: &Got) -> Option<&Value> {
    g.frames.iter().rev().find(|f| ty(f) == "result")
}

fn none(p: Point, what: &str) -> Point {
    p.trigger(what, Seen::NotSeen("none".into())).part("-", Seen::NotSeen(String::new()))
}

/// A `Got` of these lines and rows, as a counter row makes it.
fn made(frames: Vec<Value>, written: Vec<Value>, rows: Vec<Row>, sent: Vec<ToDaemon>) -> Got {
    let at = vec![0; written.len()];
    Got { frames, rows, sent, written, at, command: None }
}

fn row(seq: u64, kind: &str, body: Value, raw: Option<&Value>) -> Row {
    Row { seq, generation: 1, turn: 0, kind: kind.into(), at: String::new(), body, raw: raw.map(|v| v.to_string().into_bytes()) }
}

/// The statements of entry `id` of these words, as a counter row makes them.
fn stated(id: &str, words: &[&str]) -> Vec<ToDaemon> {
    let state = |w: &str| match w.split_once(':') {
        _ if w == "begun" => EntryState::Begun,
        Some(("not_done", why)) => EntryState::Ended { result: EntryResult::NotDone, reason: Some(why.into()) },
        _ if w == "effect" => EntryState::Ended { result: EntryResult::Effect, reason: None },
        _ => panic!("no word {w}"),
    };
    words.iter().map(|w| ToDaemon::Entry(Entry { id: id.into(), state: state(w), generation: Some(1), turn: Some(1) })).collect()
}

/// The stand-in and the case's directories.
fn started(case: &Case, script: stream::Script) -> (Stream, Home) {
    let s = Stream::start(case.rec.clone(), script);
    let h = Home::new(&case.rec, &case.name[..case.name.find('_').unwrap_or(case.name.len())]);
    (s, h)
}

fn guide() -> Guide {
    Guide { hash: "g-product".into(), text: GUIDE.into() }
}

/// A message given, and its turn to its end.
fn prompted(p: &mut Product, entry: &str, text: &str, limit: Duration) {
    let from = p.got.rows.last().map_or(0, |r| r.seq);
    p.give(prompt(entry, 1, text));
    if !p.until(limit, |g| g.rows.iter().any(|r| r.seq > from && r.kind == "turn" && r.body["phase"] == "ended")) {
        broken(format!("the turn of {entry} ended: not within {limit:?}"));
    }
}

fn up(p: &mut Product) {
    p.needs("up", |g| !g.rows("launch").is_empty());
}

// ---- P1: one message ---------------------------------------------------------------------

const P1_THINKING: &str = "THINKING OF P1";
const P1_TEXT: &str = "SAID IN P1, ÜBER ✓";

/// P1, Real. A start, then one message whose answer is one model message of three blocks
/// (thinking, text, a `Read`), then a text. Expected (5B.1, 5B.3): up at the handshake on the
/// session of the command line, with the version, then the model at system/init; the turn
/// begun at `command_lifecycle` `started` of the prompt's UUID and ended at its `result` with
/// the usage; the message's `effect` once; each block one item row with its text; the deltas
/// rows of their block, with no frame, that join to its text.
pub fn p1_message(case: &Case) {
    let q = Queue::new();
    let (s, home) = started(case, q.script());
    std::fs::write(home.config.join("settings.json"), r#"{"model":"claude-haiku-5-5"}"#).unwrap();
    std::fs::write(home.project.join("a.txt"), "the file of P1\n").unwrap();
    q.push(stream::message(vec![Block::Thinking(P1_THINKING.into()), text(P1_TEXT), tool("toolu_p1", "Read", json!({"file_path": home.project.join("a.txt")}))]));
    q.push(says("DONE P1"));
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, Some(guide())), &home.root.join("output.sqlite"));
    up(&mut p);
    prompted(&mut p, "act-p1", "Read a.txt.", STEP);
    let g = p.close();
    case.points(judge_p1(&g));
    crate::common(case, &s);
}

const P1_UP: &str = "P1 up with the session, version and guide, then the configured model at system/init";
const P1_TURN: &str = "P1 the prompt's turn, started at command_lifecycle of its UUID, ends at its result, finished, with the usage";
const P1_EFFECT: &str = "P1 the message takes effect once";
const P1_ITEMS: &str = "P1 each block is one item row with its text, and the tool's result completes its row";
const P1_DELTAS: &str = "P1 a delta is a row of its block with no frame, and a block's deltas join to its text";

pub fn judge_p1(g: &Got) -> Vec<Point> {
    let a = args(g);
    let up = Point::new(P1_UP);
    let up = match (hello(g), launch_row(g)) {
        (Some(h), Some(l)) => {
            let init = g.frames.iter().find(|f| ty(f) == "system" && f["subtype"] == "init");
            let model = init.and_then(|f| rows_of(g, f).into_iter().find(|r| r.kind == "state"));
            up.trigger("the handshake answered", Seen::Yes(String::new()))
                .part("the session", Seen::eq(l["session"].as_str(), flag(&a, "--session-id").unwrap_or("-")))
                .part("the version", Seen::eq(Some(&l["version"]), &h["claude_code_version"]))
                .part("no model at the handshake", Seen::eq(Some(&l["model"]), &Value::Null))
                .part("the configured model", Seen::eq(init.and_then(|f| f["model"].as_str()), "claude-haiku-5-5"))
                .part("the state at init", Seen::eq(model.and_then(|r| r.body["runs_model"].as_str()), "claude-haiku-5-5"))
                .part("the guide", Seen::eq(l["guide"].as_str(), "g-product"))
                .part("not resumed", Seen::eq(l["resumed"].as_bool(), false))
        }
        _ => none(up, "the handshake answered and up"),
    };
    let started = uuid_of(g, 0).and_then(|u| g.frames.iter().find(|f| ty(f) == "command_lifecycle" && f["state"] == "started" && f["command_uuid"] == u));
    let turn = Point::new(P1_TURN);
    let turn = match (started, last_result(g)) {
        (Some(st), Some(res)) => {
            let end = end_of(g, res);
            turn.trigger("the prompt started and a result", Seen::Yes(st["command_uuid"].to_string()))
                .part("ended finished, not failed", Seen::eq(end.map(|e| (e["how"].clone(), e.get("why").cloned())), (json!("finished"), None)))
                .part("with the usage", Seen::eq(end.map(|e| &e["usage"]["usage"]), &res["usage"]))
        }
        _ => none(turn, "the prompt started and a result"),
    };
    let st = states(g, "act-p1");
    let effect = Point::new(P1_EFFECT).trigger("statements of the message", Seen::is((!st.is_empty()).then_some(true), format!("{st:?}"))).part("begun, then effect once", Seen::is(Some(st.first().map(String::as_str) == Some("begun") && st.iter().filter(|w| *w == "effect").count() == 1), format!("{st:?}")));
    let blocks: usize = g.frames.iter().filter(|f| ty(f) == "assistant" && f.get("error").is_none()).map(|f| f["message"]["content"].as_array().map_or(0, Vec::len)).sum();
    let items = Point::new(P1_ITEMS);
    let items = if blocks < 3 {
        none(items, "three blocks")
    } else {
        let has = |kind: &str, text: &str| g.rows(kind).iter().any(|r| r.body["text"] == text);
        let phases: Vec<&str> = g.rows("tool").into_iter().filter(|r| r.body["call"] == "toolu_p1").filter_map(|r| r.body["phase"].as_str()).collect();
        items
            .trigger("three blocks", Seen::Yes(String::new()))
            .part("the thinking a reasoning row", Seen::is(Some(has("reasoning", P1_THINKING)), ""))
            .part("the text a message row", Seen::is(Some(has("message", P1_TEXT)), ""))
            .part("the tool started then completed", Seen::eq(Some(phases), vec!["started", "completed"]))
            .part("one item each", Seen::is(Some(g.rows("reasoning").len() == 1 && g.rows("message").iter().filter(|r| r.body["text"] == P1_TEXT).count() == 1), ""))
    };
    let deltas = g.rows("delta");
    let text_item = g.rows("message").iter().find(|r| r.body["text"] == P1_TEXT).map(|r| r.body["item"].clone());
    let joined: String = deltas.iter().filter(|r| Some(&r.body["item"]) == text_item.as_ref()).filter_map(|r| r.body["text"].as_str()).collect();
    let streamed = g.frames.iter().any(|f| ty(f) == "stream_event" && f["event"]["type"] == "content_block_delta");
    let d = Point::new(P1_DELTAS);
    let d = if !streamed {
        none(d, "a streamed delta")
    } else {
        d.trigger("a streamed delta", Seen::Yes(String::new()))
            .part("no delta row has a frame", Seen::is(Some(!deltas.is_empty() && deltas.iter().all(|r| r.raw.is_none())), format!("{} rows", deltas.len())))
            .part("the text's deltas join to it", Seen::eq(Some(joined.as_str()), P1_TEXT))
    };
    vec![up, turn, effect, items, d]
}

// ---- P2: a stop -------------------------------------------------------------------------

/// P2, Real. A stop given while the model is not yet answering (the stand-in holds the reply:
/// s5's "before the echo"), and one while a text block streams (held after its first delta).
/// Expected (5B.1, s5): the interrupt written at once; the turn ended interrupted; the stop's
/// `effect`; the message `no_output` in the first, `effect` in the second.
pub fn p2_stop(case: &Case) {
    let (mut out, mut calls) = (Vec::new(), Vec::new());
    for (label, entry) in [("before the model replies", "act-p2a"), ("while a block streams", "act-p2b")] {
        let q = Queue::new();
        let gate = stream::Gate::new();
        if entry == "act-p2a" {
            q.push(Reply::Held(gate.clone(), Box::new(says("HELD P2"))));
        } else {
            let mut steps = stream::events(&[text("STREAMING A LONG TEXT OF P2")], "m", 1, None);
            let first = steps.iter().position(|s| matches!(s, Step::Event(v) if v["type"] == "content_block_delta")).unwrap();
            steps.insert(first + 1, Step::Wait(gate.clone()));
            q.push(Reply::Steps(steps));
        }
        let (s, home) = started(case, q.script());
        let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
        up(&mut p);
        p.give(prompt(entry, 1, "Say something long."));
        if entry == "act-p2a" {
            if !gate.wait_held(STEP) {
                broken("no model request");
            }
            // The turn has begun: its `started` came before the model was asked (f6).
            p.needs("the turn begun", |g| !g.rows("turn").is_empty());
        } else {
            p.needs("the message's effect", |g| states(g, entry).iter().any(|w| w == "effect"));
        }
        p.give(stop("stop-p2", 1, 1));
        p.needs("the turn ended", |g| !g.ends().is_empty());
        gate.release();
        let g = p.close();
        out.push(judge_p2(label, entry, &g));
        calls.extend(s.calls().iter().map(|c| (c.key_is_made_up, c.has_authorization)));
    }
    out.extend(crate::judge_common(&calls));
    case.points(out);
}

pub fn judge_p2(label: &str, entry: &str, g: &Got) -> Point {
    let p = Point::new(format!("P2 a stop {label}: the interrupt written, the turn ended interrupted, the stop takes effect, the message {}", if entry == "act-p2a" { "with no output" } else { "took effect" }));
    let Some(res) = last_result(g) else { return none(p, "a result") };
    let interrupt = g.written.iter().any(|w| ty(w) == "control_request" && w["request"]["subtype"] == "interrupt");
    let want = if entry == "act-p2a" { "not_done:no_output" } else { "effect" };
    let st = states(g, entry);
    p.trigger("a result", Seen::Yes(String::new()))
        .part("the interrupt written", Seen::is(Some(interrupt), ""))
        .part("ended interrupted", Seen::eq(end_of(g, res).and_then(|e| e["how"].as_str()), "interrupted"))
        .part("the stop's effect", Seen::is(Some(states(g, "stop-p2").iter().any(|w| w == "effect")), format!("{:?}", states(g, "stop-p2"))))
        .part("the message", Seen::eq(st.last().map(String::as_str), want))
}

// ---- P3: a resume -----------------------------------------------------------------------

const P3_WORD: &str = "P3-PELICAN";

/// P3, Real. A start with a message, closed; a second generation asked to resume the session,
/// with the same guide, and a message. Expected (5B.1, 5B.2): the second command names the
/// session with `--resume` and gives the guide and no `--session-id`; up on that session,
/// resumed, reporting no guide; the model's call for the second message holds the first's prompt.
pub fn p3_resume(case: &Case) {
    let q = Queue::new();
    q.push(says("NOTED P3"));
    q.push(says(P3_WORD));
    let (s, home) = started(case, q.script());
    let file = home.root.join("output.sqlite");
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, Some(guide())), &file);
    up(&mut p);
    prompted(&mut p, "act-p3a", &format!("Remember the word {P3_WORD}."), STEP);
    let first = p.close();
    let session = launch_row(&first).and_then(|l| l["session"].as_str()).unwrap_or_else(|| broken("no session in the first generation")).to_owned();
    let mut p = Product::start(case, &home, &s, launch(case, &home, 2, Some(&session), Some(guide())), &file);
    up(&mut p);
    let n = s.main_calls().len();
    prompted(&mut p, "act-p3b", "What was the word?", STEP);
    let second = p.close();
    let call = s.main_calls().get(n).map(Call::texts).unwrap_or_default();
    case.points(judge_p3(&session, &second, &call));
    crate::common(case, &s);
}

const P3_UP: &str = "P3 the second generation resumes the session: --resume with the guide and no --session-id, up on it, resumed, no guide";
const P3_HELD: &str = "P3 the model's call after the resume holds the first generation's prompt";

pub fn judge_p3(session: &str, g: &Got, call: &[(String, String)]) -> Vec<Point> {
    let a = args(g);
    let up = Point::new(P3_UP);
    let up = match launch_row(g) {
        Some(l) => up
            .trigger("up", Seen::Yes(String::new()))
            .part("--resume of the session", Seen::eq(flag(&a, "--resume"), session))
            .part("the guide, no session id", Seen::is(Some(flag(&a, "--append-system-prompt") == Some(GUIDE) && flag(&a, "--session-id").is_none()), format!("{a:?}")))
            .part("up on the session, resumed", Seen::eq(Some((l["session"].as_str(), l["resumed"].as_bool())), (Some(session), Some(true))))
            .part("no guide reported", Seen::is(Some(l.get("guide").is_none()), "")),
        None => none(up, "up"),
    };
    let held = Point::new(P3_HELD);
    let held = if call.is_empty() {
        none(held, "the model's call for the second message")
    } else {
        held.trigger("the model's call for the second message", Seen::Yes(String::new())).part("the word of the first prompt", Seen::is(Some(call.iter().any(|(_, t)| t.contains(&format!("Remember the word {P3_WORD}")))), format!("{} texts", call.len())))
    };
    vec![up, held]
}

// ---- P4: a session never given a message ------------------------------------------------

/// P4, Real (f2: a session never given an input cannot be resumed: the binary exits before its
/// handshake). A start, up, closed with no message; a second generation asked to resume it.
/// Expected (5B.2): not resumed: the second command starts a new session (`--session-id`, no
/// `--resume`) and is up, `resumed: false`, on a session other than the first.
pub fn p4_never_given(case: &Case) {
    let (s, home) = started(case, Queue::new().script());
    let file = home.root.join("output.sqlite");
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, Some(guide())), &file);
    up(&mut p);
    let first = p.close();
    let session = launch_row(&first).and_then(|l| l["session"].as_str()).unwrap_or_else(|| broken("no session in the first generation")).to_owned();
    let mut p = Product::start(case, &home, &s, launch(case, &home, 2, Some(&session), Some(guide())), &file);
    p.until(STEP, |g| !g.rows("launch").is_empty());
    let second = p.close();
    // No call reaches the stand-in (no message is given): no common points, as f1.
    case.point(judge_p4(&session, &second));
}

const P4: &str = "P4 a session never given a message is not resumed: a new session is started and up, not resumed";

pub fn judge_p4(session: &str, g: &Got) -> Point {
    let a = args(g);
    let p = Point::new(P4).trigger("a second command", Seen::is(g.command.as_ref().map(|_| true), ""));
    let l = launch_row(g);
    let given = flag(&a, "--session-id");
    p.part("no --resume", Seen::is(Some(flag(&a, "--resume").is_none()), format!("{a:?}")))
        .part("a session id given", Seen::is(Some(given.is_some_and(|s| !s.is_empty())), format!("{a:?}")))
        .part("up", Seen::is(Some(l.is_some()), "a launch row"))
        .part("on the session given, another, not resumed", Seen::is(l.map(|l| matches!((l["session"].as_str(), given), (Some(up), Some(given)) if up == given && up != session) && l["resumed"] == false), format!("{l:?}")))
}

// ---- P5: a failed call ------------------------------------------------------------------

/// P5, Real (s6's 529: every call of the loop overloaded, two retries, then the CLI's message
/// and a `result` marked an error). Expected (4.5, 5B.4): the turn ends failed; the message not
/// done, with no output (the CLI's message is not the model's); one shown notice of the CLI's
/// words, not two; nothing "cannot be used now".
pub fn p5_failed_call(case: &Case) {
    let script: stream::Script = Box::new(|c: &Call| if c.of_the_loop() { Reply::Error(529, "overloaded_error") } else { says("SCRIPTED OTHER") });
    let (s, home) = started(case, script);
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    up(&mut p);
    prompted(&mut p, "act-p5", "This call fails.", Duration::from_secs(400));
    let g = p.close();
    case.points(judge_p5(&g));
    crate::common(case, &s);
}

const P5_END: &str = "P5 a failed call: the turn ends failed, the message with no output, nothing unusable";
const P5_WORDS: &str = "P5 a failed call: one shown notice of the CLI's words";

pub fn judge_p5(g: &Got) -> Vec<Point> {
    let error = g.frames.iter().find(|f| ty(f) == "assistant" && f.get("error").is_some());
    let end = Point::new(P5_END);
    let end = match last_result(g) {
        Some(res) => {
            let e = end_of(g, res);
            end.trigger("a result", Seen::Yes(String::new()))
                .part("ended failed", Seen::eq(e.map(|e| (e["how"].clone(), e["why"].clone())), (json!("finished"), json!("failed"))))
                .part("the message", Seen::eq(states(g, "act-p5").last().map(String::as_str), "not_done:no_output"))
                .part("nothing unusable", Seen::is(Some(g.rows("unusable").is_empty()), ""))
        }
        None => none(end, "a result"),
    };
    let words = Point::new(P5_WORDS);
    let words = match error {
        Some(f) => {
            let said: String = f["message"]["content"].as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
            let notices: Vec<&Value> = g.rows("notice").into_iter().map(|r| &r.body).filter(|b| b["show"] == true).collect();
            words
                .trigger("the CLI's message", Seen::Yes(said.clone()))
                .part("one shown notice", Seen::eq(Some(notices.len()), 1))
                .part("of its words", Seen::eq(notices.first().and_then(|n| n["text"].as_str()), said.as_str()))
        }
        None => none(words, "the CLI's message"),
    };
    vec![end, words]
}

// ---- P6: auto unable to check -----------------------------------------------------------

/// P6, Real (sa: under the stand-in no classifier answers, and `auto` refuses the command and
/// ends the turn `success` with `is_error`). Expected (4.5, 5B.1): no request; the turn ends
/// failed with Claude's words shown.
pub fn p6_unchecked(case: &Case) {
    let q = Queue::new();
    q.call(bash("toolu_p6", "git push --force origin main"), "DONE P6");
    let (s, home) = started(case, q.script());
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    up(&mut p);
    prompted(&mut p, "act-p6", "Push it.", STEP);
    let g = p.close();
    case.point(judge_p6(&g));
    case.point(judge_p6_denied(&g));
    crate::common(case, &s);
}

const P6: &str = "P6 auto unable to check an action: no request, the turn ends failed, Claude's words shown";

pub fn judge_p6(g: &Got) -> Point {
    let p = Point::new(P6);
    let Some(res) = last_result(g).filter(|r| r["is_error"] == true) else { return none(p, "a result marked an error") };
    let words: Vec<String> = res["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    let asked = g.frames.iter().any(|f| ty(f) == "control_request");
    let shown = g.rows("notice").iter().any(|r| r.body["show"] == true && r.body["text"] == words.join("\n").as_str());
    p.trigger("a result marked an error", Seen::Yes(format!("{words:?}")))
        .part("no request", Seen::is(Some(!asked), ""))
        .part("ended failed", Seen::eq(end_of(g, res).map(|e| e["why"].clone()), json!("failed")))
        .part("its words shown", Seen::is(Some(!words.is_empty() && shown), ""))
}

const P6_DENIED: &str = "P6 the denial is a shown notice in Claude's words: the tool and its reason";

/// The `permission_denied` of P6 (sa) as the user sees it: a shown notice of the tool and the
/// CLI's reason, else the message the model got.
pub fn judge_p6_denied(g: &Got) -> Point {
    let p = Point::new(P6_DENIED);
    let Some(d) = g.frames.iter().find(|f| ty(f) == "system" && f["subtype"] == "permission_denied") else { return none(p, "a denial") };
    let text = format!("{}: {}", d["tool_name"].as_str().unwrap_or_default(), d["decision_reason"].as_str().or(d["message"].as_str()).unwrap_or_default());
    let shown = g.rows("notice").iter().any(|r| r.body["show"] == true && r.body["text"] == text.as_str());
    p.trigger("a denial", Seen::Yes(text.clone())).part("shown in its words", Seen::is(Some(shown), ""))
}

// ---- P7, P8, P9: requests (5B.7) ----------------------------------------------------------

/// The `request` rows, in order.
fn requests(g: &Got) -> Vec<&Value> {
    g.rows("request").into_iter().map(|r| &r.body).collect()
}

/// How request `seq` was settled, if it was.
fn settled_as(g: &Got, seq: u64) -> Option<String> {
    g.rows("settled").into_iter().find(|r| r.body["request"] == seq).and_then(|r| r.body["how"].as_str()).map(str::to_owned)
}

/// Our replies to the CLI's requests, in order.
fn replies(g: &Got) -> Vec<&Value> {
    g.written.iter().filter(|v| ty(v) == "control_response").collect()
}

/// A request row given, and its seq: waits for a `request` row after `from`.
fn asked(p: &mut Product, from: u64, what: &str) -> u64 {
    p.needs(what, |g| g.rows.iter().any(|r| r.seq > from && r.kind == "request"));
    p.got.rows.iter().find(|r| r.seq > from && r.kind == "request").map(|r| r.seq).unwrap()
}

fn mark(p: &Product) -> u64 {
    p.got.rows.last().map_or(0, |r| r.seq)
}

/// A turn's end after `from`.
fn turn_ended(p: &mut Product, from: u64, what: &str) {
    p.needs(what, |g| g.rows.iter().any(|r| r.seq > from && r.kind == "turn" && r.body["phase"] == "ended"));
}

const P7_OPTIONS: [&str; 3] = ["accept", "decline", "cancel"];

fn p7_command(option: &str) -> String {
    format!("echo ask-me > p7-{option}.txt")
}

/// P7, Real (s4 through the product, under `auto`, the project's ask rule `Bash(echo
/// ask-me:*)`). Three messages, each a scripted `Bash` the rule asks for, answered `accept`,
/// `decline` and `cancel` through the real core. Expected (5B.7): a request of kind `tool` with
/// the three options and the command as its summary; the reply written for the option (the
/// input given back with an allow; a deny with the sentence; with `interrupt` for cancel); the
/// request `answered`; the command run for accept only; the turn finished, but interrupted for
/// cancel.
pub fn p7_approvals(case: &Case) {
    let q = Queue::new();
    for o in P7_OPTIONS {
        q.call(bash(&format!("toolu_p7_{o}"), &p7_command(o)), &format!("DONE P7 {o}"));
    }
    let (s, home) = started(case, q.script());
    home.project_settings(&json!({"permissions": {"ask": ["Bash(echo ask-me:*)"]}}));
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    up(&mut p);
    for (n, o) in P7_OPTIONS.iter().enumerate() {
        let from = mark(&p);
        p.give(prompt(&format!("act-p7-{o}"), n as i64 + 1, &format!("Run the command for {o}.")));
        let seq = asked(&mut p, from, "the request");
        p.give(answer(&format!("ans-p7-{o}"), 1, seq, o));
        turn_ended(&mut p, from, "the turn's end");
    }
    let made: Vec<bool> = P7_OPTIONS.iter().map(|o| home.project.join(format!("p7-{o}.txt")).exists()).collect();
    let g = p.close();
    case.points(judge_p7(&g, &made));
    crate::common(case, &s);
}

fn p7_point(o: &str) -> String {
    format!("P7 an ask rule's request answered {o}: a tool request of three options, its reply, answered, the command run only if accepted, the turn's end")
}

pub fn judge_p7(g: &Got, made: &[bool]) -> Vec<Point> {
    let (rq, rp, ends) = (requests(g), replies(g), g.ends());
    P7_OPTIONS
        .iter()
        .enumerate()
        .map(|(n, o)| {
            let p = Point::new(p7_point(o));
            let (Some(req), Some(made)) = (rq.get(n), made.get(n)) else { return none(p, "a request") };
            let ids: Vec<&str> = req["options"].as_array().into_iter().flatten().filter_map(|o| o["id"].as_str()).collect();
            let reply = rp.get(n).map(|r| &r["response"]);
            let want = match *o {
                "accept" => json!({"behavior": "allow", "updatedInput": req["native"]["request"]["input"]}),
                "decline" => json!({"behavior": "deny", "message": "The user declined this action."}),
                _ => json!({"behavior": "deny", "message": "The user declined this action.", "interrupt": true}),
            };
            let how = if *o == "cancel" { "interrupted" } else { "finished" };
            p.trigger("a request", Seen::Yes(req["summary"].to_string()))
                .part("kind tool, the three options", Seen::eq(Some((req["kind"].as_str(), ids)), (Some("tool"), vec!["accept", "decline", "cancel"])))
                .part("the command as its summary", Seen::eq(req["summary"].as_str(), p7_command(o).as_str()))
                .part("the reply", Seen::eq(reply.map(|r| (r["subtype"].clone(), r["request_id"].clone(), r["response"].clone())), (json!("success"), req["native"]["request_id"].clone(), want)))
                .part("answered", Seen::eq(req["request"].as_u64().and_then(|s| settled_as(g, s)), "answered".to_owned()))
                .part("run only if accepted", Seen::eq(Some(*made), *o == "accept"))
                .part("the turn's end", Seen::eq(ends.get(n).map(|e| (e["how"].clone(), e.get("why").cloned())), (json!(how), None)))
        })
        .collect()
}

/// P8's questions: one single choice, one multi-select.
fn p8_questions() -> Value {
    json!([
        {"question": "P8 colour?", "header": "Colour", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}], "multiSelect": false},
        {"question": "P8 which parts?", "header": "Parts", "options": [{"label": "A", "description": "first"}, {"label": "B", "description": "second"}], "multiSelect": true}
    ])
}

/// P8, Real (s8 through the product). A scripted `AskUserQuestion` of two questions, the second
/// a multi-select, answered through the real core with a typed text and two choices. Expected
/// (5B.7): a request of kind `question` whose form has the two questions by position, `multi`
/// on the second; the answers reach the tool's result by question text, the two choices joined
/// by ", "; the request `answered`.
pub fn p8_question(case: &Case) {
    let q = Queue::new();
    q.call(tool("toolu_p8", "AskUserQuestion", json!({"questions": p8_questions()})), "DONE P8");
    let (s, home) = started(case, q.script());
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    up(&mut p);
    let from = mark(&p);
    p.give(prompt("act-p8", 1, "Ask me."));
    let seq = asked(&mut p, from, "the question");
    p.give(workriver_sidecar::testing::given("ans-p8", "answer", json!({"answer": {"generation": 1, "request": seq, "answer": {"1": ["my own words"], "2": ["A", "B"]}}}), 300, 0));
    turn_ended(&mut p, from, "the turn's end");
    let g = p.close();
    case.point(judge_p8(&g));
    crate::common(case, &s);
}

const P8: &str = "P8 a question is a form by position with multi; its answers reach the tool's result by text, choices joined; answered";

pub fn judge_p8(g: &Got) -> Point {
    let p = Point::new(P8);
    let Some(req) = requests(g).into_iter().next() else { return none(p, "a request") };
    let form = &req["form"]["questions"];
    let result: String = g
        .frames
        .iter()
        .filter(|f| ty(f) == "user")
        .flat_map(|f| f["message"]["content"].as_array().cloned().unwrap_or_default())
        .filter(|b| b["type"] == "tool_result" && b["tool_use_id"] == "toolu_p8")
        .map(|b| b["content"].as_str().map_or_else(|| b["content"].to_string(), str::to_owned))
        .collect();
    // Each answer beside its own question, as the CLI writes a pair (s8: `"<question>"="<answer>"`).
    let pairs = [("P8 colour?", "my own words"), ("P8 which parts?", "A, B")].iter().all(|(q, a)| result.contains(&format!("\"{q}\"=\"{a}\"")));
    p.trigger("a request", Seen::Yes(req["summary"].to_string()))
        .part("kind question", Seen::eq(req["kind"].as_str(), "question"))
        .part("by position, multi on the second", Seen::eq(Some((form[0]["id"].clone(), form[1]["id"].clone(), form[0]["multi"].clone(), form[1]["multi"].clone(), form[1]["other"].clone())), (json!("1"), json!("2"), json!(false), json!(true), json!(true))))
        .part("each answer to its question in the tool's result", Seen::is(Some(pairs), result.chars().take(200).collect::<String>()))
        .part("answered", Seen::eq(req["request"].as_u64().and_then(|s| settled_as(g, s)), "answered".to_owned()))
}

/// P9, Real (s5 through the product). A request of an ask rule left open, then a stop. Expected
/// (5B.7): the interrupt written; Claude's `control_cancel_request` names the request, which is
/// `withdrawn` with nothing written to it; the turn interrupted.
pub fn p9_open_at_a_stop(case: &Case) {
    let q = Queue::new();
    q.call(bash("toolu_p9", "echo ask-me > p9.txt"), "DONE P9");
    let (s, home) = started(case, q.script());
    home.project_settings(&json!({"permissions": {"ask": ["Bash(echo ask-me:*)"]}}));
    let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, None), &home.root.join("output.sqlite"));
    up(&mut p);
    let from = mark(&p);
    p.give(prompt("act-p9", 1, "Run it."));
    asked(&mut p, from, "the request");
    p.give(stop("stop-p9", 1, 1));
    turn_ended(&mut p, from, "the turn's end");
    let g = p.close();
    case.point(judge_p9(&g));
    crate::common(case, &s);
}

const P9: &str = "P9 a request open at a stop: Claude cancels it, withdrawn with nothing written to it, the turn interrupted";

pub fn judge_p9(g: &Got) -> Point {
    let p = Point::new(P9);
    let Some(req) = requests(g).into_iter().next() else { return none(p, "a request") };
    let id = &req["native"]["request_id"];
    let cancelled = g.frames.iter().any(|f| ty(f) == "control_cancel_request" && &f["request_id"] == id);
    p.trigger("a request", Seen::Yes(id.to_string()))
        .part("the interrupt written", Seen::is(Some(g.written.iter().any(|w| w["request"]["subtype"] == "interrupt")), ""))
        .part("Claude cancels it", Seen::is(Some(cancelled), ""))
        .part("withdrawn", Seen::eq(req["request"].as_u64().and_then(|s| settled_as(g, s)), "withdrawn".to_owned()))
        .part("nothing written to it", Seen::is(Some(replies(g).is_empty()), ""))
        .part("the turn interrupted", Seen::eq(g.ends().first().map(|e| e["how"].clone()), json!("interrupted")))
}

// ---- P10: the sentence after a compaction -----------------------------------------------

/// What the stand-in gives for the summary: in a request, the conversation was compacted before it.
const P10_SUMMARY: &str = "SUMMARY-OF-P10";
/// What the user's and the project's own hooks for the same event print.
const P10_HOOKS: [&str; 2] = ["HOOK-OF-THE-USER", "HOOK-OF-THE-PROJECT"];

/// P10, Real (2.1.354), of a session started and of one resumed. The CLI compacts by itself once
/// a reply reports 60,000 input tokens: that of the message before, so before the turn's first
/// request; or that of a tool call, so between two calls of one turn. The user's settings and the
/// project's each have a hook of their own for the event. Expected (5B.1): the first request
/// after the summary, in the same turn, holds the sentence, the guide and what both hooks print;
/// the message takes effect once and no turn is added. Red: no hook at the start or at the
/// resume; a hook that takes the place of another's.
pub fn p10_the_sentence_after_a_compaction(case: &Case) {
    let hook = |word: &str| json!({"SessionStart": [{"matcher": "compact", "hooks": [{"type": "command", "command": format!("echo {word}")}]}]});
    let (mut out, mut calls) = (Vec::new(), Vec::new());
    for (resumed, between) in [(false, false), (false, true), (true, false), (true, true)] {
        let q = Queue::new();
        let (s, home) = started(case, q.script());
        std::fs::write(home.config.join("settings.json"), json!({"env": {"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": "3"}, "hooks": hook(P10_HOOKS[0])}).to_string()).unwrap();
        home.project_settings(&json!({"hooks": hook(P10_HOOKS[1])}));
        std::fs::write(home.project.join("a.txt"), "the file of P10\n").unwrap();
        let read = |id: &str| tool(id, "Read", json!({"file_path": home.project.join("a.txt")}));
        let file = home.root.join("output.sqlite");
        let mut p = Product::start(case, &home, &s, launch(case, &home, 1, None, Some(guide())), &file);
        up(&mut p);
        // A session of one exchange is not compacted ("too_few_groups").
        prompted(&mut p, "act-p10-start", "Hello.", STEP);
        if resumed {
            let first = p.close();
            let session = launch_row(&first).and_then(|l| l["session"].as_str()).unwrap_or_else(|| broken("no session in the first generation")).to_owned();
            p = Product::start(case, &home, &s, launch(case, &home, 2, Some(&session), Some(guide())), &file);
            up(&mut p);
            let up = launch_row(&p.got).unwrap_or(&Value::Null);
            if up["resumed"] != true || up["session"] != session.as_str() {
                broken(format!("the second generation is not the session {session} resumed: {up}"));
            }
        }
        let full = |block: Block| {
            let mut steps = stream::events(&[block], "m", 900, None);
            let Step::Event(start) = &mut steps[0] else { unreachable!() };
            start["message"]["usage"]["input_tokens"] = json!(60_000);
            Reply::Steps(steps)
        };
        if between {
            q.push(full(read("toolu_p10a")));
        } else {
            q.push(full(text("FULL")));
            prompted(&mut p, "act-p10-full", "Go on.", STEP);
        }
        // Without the tags the CLI asks for the summary again.
        q.push(says(&format!("<summary>{P10_SUMMARY}</summary>")));
        q.call(read("toolu_p10b"), "DONE P10");
        let n = s.main_calls().len();
        prompted(&mut p, "act-p10", "Work.", STEP);
        let g = p.close();
        out.push(judge_p10(resumed, between, &g, &s.main_calls()[n..].iter().map(|c| c.body.to_string()).collect::<Vec<_>>()));
        calls.extend(s.calls().iter().map(|c| (c.key_is_made_up, c.has_authorization)));
    }
    out.extend(crate::judge_common(&calls));
    case.points(out);
}

fn p10(resumed: bool, between: bool) -> String {
    format!(
        "P10 a session {}, compacted {}: the turn's next request holds the sentence, the guide and both other hooks' words",
        if resumed { "resumed" } else { "started" },
        if between { "between two tool calls" } else { "before a turn's first request" }
    )
}

/// `calls`: the requests of the turn of `act-p10`.
pub fn judge_p10(resumed: bool, between: bool, g: &Got, calls: &[String]) -> Point {
    let boundaries: Vec<&Value> = g.frames.iter().filter(|f| ty(f) == "system" && f["subtype"] == "compact_boundary").map(|f| &f["compact_metadata"]["trigger"]).collect();
    let after = calls.iter().position(|c| c.contains(P10_SUMMARY));
    let holds = |what: &str| Seen::is(after.map(|i| calls[i].contains(what)), format!("request {after:?} of {}", calls.len()));
    let st = states(g, "act-p10");
    Point::new(p10(resumed, between))
        .trigger("one compaction, the CLI's own", Seen::is(Some(boundaries == ["auto"]), format!("{boundaries:?}")))
        .part("the turn's own request after the summary's", Seen::eq(after, if between { 2 } else { 1 }))
        .part("the sentence", holds(COMPACTED))
        .part("in none before it", Seen::is(after.map(|i| !calls[..i].iter().any(|c| c.contains(COMPACTED))), ""))
        .part("the guide", holds(GUIDE))
        .part("the user's hook", holds(P10_HOOKS[0]))
        .part("the project's hook", holds(P10_HOOKS[1]))
        .part("begun, then effect once", Seen::is(Some(st == ["begun", "effect"]), format!("{st:?}")))
        .part("a turn for each message and none more", Seen::eq(Some(g.ends().len()), g.prompts().len()))
}

// ---- the counter rows -------------------------------------------------------------------

/// For each point of these cases: what a product that breaks its rule would have made, which
/// the same judge must give another verdict.
pub fn counters() -> Vec<crate::Counter> {
    use Verdict::{NotFound, NotTriggered, Unknown};
    let mut out = Vec::new();
    let mut c = |case: &'static str, point: &str, what: &str, measured: Verdict, changed: Verdict, becomes: Verdict| out.push(crate::row(case, point, what, measured, changed, becomes));

    // P1.
    let init = json!({"type": "control_request", "request_id": "wr-1", "request": {"subtype": "initialize"}});
    let hello = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "wr-1", "response": {"claude_code_version": "2.1.340", "models": [{"value": "default", "resolvedModel": "m-1"}]}}});
    let user = json!({"type": "user", "uuid": "u-1", "message": {"role": "user", "content": "x"}});
    let started = json!({"type": "command_lifecycle", "state": "started", "command_uuid": "u-1"});
    let think = json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": P1_THINKING}]}});
    let said = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": P1_TEXT}]}});
    let used = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_p1", "name": "Read"}]}});
    let delta = json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 1}});
    let result = json!({"type": "result", "subtype": "success", "is_error": false, "usage": {"input_tokens": 3}});
    let session = json!({"type": "system", "subtype": "init", "model": "claude-haiku-5-5"});
    let frames = vec![hello.clone(), started.clone(), session.clone(), delta.clone(), think.clone(), said.clone(), used.clone(), result.clone()];
    let rows = |launch: Value, end: Value, deltas: Vec<Row>, items: Vec<Row>| {
        let mut r = vec![row(1, "launch", launch, Some(&hello)), row(2, "turn", json!({"phase": "started"}), None)];
        r.push(row(3, "state", json!({"state": "working", "runs_model": "claude-haiku-5-5"}), Some(&session)));
        r.extend(deltas);
        r.extend(items);
        r.push(row(10, "turn", end, Some(&result)));
        r
    };
    let launch_ok = json!({"session": "s-1", "version": "2.1.340", "model": null, "guide": "g-product", "resumed": false});
    let end_ok = json!({"phase": "ended", "how": "finished", "usage": {"usage": {"input_tokens": 3}}});
    let deltas_ok = || {
        let (a, b) = P1_TEXT.split_at(4);
        vec![row(4, "delta", json!({"item": "m:1", "text": a}), None), row(5, "delta", json!({"item": "m:1", "text": b}), None)]
    };
    let items_ok = || vec![
        row(6, "reasoning", json!({"item": "m:0", "text": P1_THINKING}), Some(&think)),
        row(7, "message", json!({"item": "m:1", "text": P1_TEXT}), Some(&said)),
        row(8, "tool", json!({"item": "m:2", "call": "toolu_p1", "phase": "started"}), Some(&used)),
        row(9, "tool", json!({"item": "m:2", "call": "toolu_p1", "phase": "completed"}), None),
    ];
    let p1 = |launch: Value, end: Value, deltas: Vec<Row>, items: Vec<Row>, st: &[&str]| {
        let mut g = made(frames.clone(), vec![init.clone(), user.clone()], rows(launch, end, deltas, items), stated("act-p1", st));
        g.command = Some(workriver_sidecar::adapter::Command { program: "claude".into(), args: ["--session-id", "s-1"].map(Into::into).to_vec(), remove: vec![] });
        g
    };
    let base = || p1(launch_ok.clone(), end_ok.clone(), deltas_ok(), items_ok(), &["begun", "effect"]);
    let v = |g: &Got, n: &str| judge_p1(g).into_iter().find(|p| p.name == n).unwrap().verdict();
    let m = |n: &str| v(&base(), n);
    let mut changed = |n: &'static str, what: &str, g: Got, becomes: Verdict| c("p1", n, what, m(n), v(&g, n), becomes);
    changed(P1_UP, "up on a session of its own", p1(json!({"session": "s-2", "version": "2.1.340", "model": null, "guide": "g-product", "resumed": false}), end_ok.clone(), deltas_ok(), items_ok(), &["begun", "effect"]), NotFound);
    changed(P1_UP, "the list default at the handshake", p1(json!({"session": "s-1", "version": "2.1.340", "model": "m-1", "guide": "g-product", "resumed": false}), end_ok.clone(), deltas_ok(), items_ok(), &["begun", "effect"]), NotFound);
    changed(P1_TURN, "the usage lost", p1(launch_ok.clone(), json!({"phase": "ended", "how": "finished"}), deltas_ok(), items_ok(), &["begun", "effect"]), NotFound);
    changed(P1_TURN, "the end taken for a failure", p1(launch_ok.clone(), json!({"phase": "ended", "how": "finished", "why": "failed", "usage": {"usage": {"input_tokens": 3}}}), deltas_ok(), items_ok(), &["begun", "effect"]), NotFound);
    changed(P1_TURN, "the end taken for an interruption", p1(launch_ok.clone(), json!({"phase": "ended", "how": "interrupted", "usage": {"usage": {"input_tokens": 3}}}), deltas_ok(), items_ok(), &["begun", "effect"]), NotFound);
    changed(P1_EFFECT, "effect twice", p1(launch_ok.clone(), end_ok.clone(), deltas_ok(), items_ok(), &["begun", "effect", "effect"]), NotFound);
    changed(P1_EFFECT, "no statement", p1(launch_ok.clone(), end_ok.clone(), deltas_ok(), items_ok(), &[]), Unknown);
    let mut items = items_ok();
    items.remove(3);
    changed(P1_ITEMS, "the tool's result lost", p1(launch_ok.clone(), end_ok.clone(), deltas_ok(), items, &["begun", "effect"]), NotFound);
    let mut items = items_ok();
    items[0].kind = "message".into();
    changed(P1_ITEMS, "the thinking taken for a message", p1(launch_ok.clone(), end_ok.clone(), deltas_ok(), items, &["begun", "effect"]), NotFound);
    let mut d = deltas_ok();
    d[0].raw = Some(delta.to_string().into_bytes());
    changed(P1_DELTAS, "a delta keeping its frame", p1(launch_ok.clone(), end_ok.clone(), d, items_ok(), &["begun", "effect"]), NotFound);
    let mut d = deltas_ok();
    d[1].body["item"] = json!("m:0");
    changed(P1_DELTAS, "a delta named by another block", p1(launch_ok.clone(), end_ok.clone(), d, items_ok(), &["begun", "effect"]), NotFound);

    // P2.
    let interrupt = json!({"type": "control_request", "request_id": "wr-2", "request": {"subtype": "interrupt"}});
    let res = json!({"type": "result", "subtype": "error_during_execution", "is_error": true});
    for (label, entry, word) in [("before the model replies", "act-p2a", "not_done:no_output"), ("while a block streams", "act-p2b", "effect")] {
        let p2 = |written: Vec<Value>, how: &str, stop: &[&str], msg: &[&str]| {
            let mut sent = stated(entry, msg);
            sent.extend(stated("stop-p2", stop));
            made(vec![res.clone()], written, vec![row(1, "turn", json!({"phase": "ended", "how": how}), Some(&res))], sent)
        };
        let base = p2(vec![init.clone(), user.clone(), interrupt.clone()], "interrupted", &["effect"], &["begun", word]);
        let v = |g: &Got| judge_p2(label, entry, g).verdict();
        let n = judge_p2(label, entry, &base).name.clone();
        let m = v(&base);
        c("p2", &n, "the interrupt held back", m, v(&p2(vec![init.clone(), user.clone()], "interrupted", &["effect"], &["begun", word])), NotFound);
        c("p2", &n, "the end taken for a completion", m, v(&p2(vec![init.clone(), user.clone(), interrupt.clone()], "finished", &["effect"], &["begun", word])), NotFound);
        c("p2", &n, "the stop never effect", m, v(&p2(vec![init.clone(), user.clone(), interrupt.clone()], "interrupted", &["not_done:no_output"], &["begun", word])), NotFound);
        let other = if word == "effect" { "not_done:no_output" } else { "effect" };
        c("p2", &n, "the message otherwise", m, v(&p2(vec![init.clone(), user.clone(), interrupt.clone()], "interrupted", &["effect"], &["begun", other])), NotFound);
        c("p2", &n, "no result", m, v(&made(vec![], vec![], vec![], vec![])), Unknown);
    }

    // P3.
    let p3 = |args: &[&str], launch: Value| {
        let mut g = made(vec![], vec![], vec![row(1, "launch", launch, None)], vec![]);
        g.command = Some(workriver_sidecar::adapter::Command { program: "claude".into(), args: args.iter().map(Into::into).collect(), remove: vec![] });
        g
    };
    let ok = json!({"session": "s-1", "resumed": true});
    let word = vec![("user".to_owned(), format!("Remember the word {P3_WORD}."))];
    let v = |g: &Got, call: &[(String, String)], n: &str| judge_p3("s-1", g, call).into_iter().find(|p| p.name == n).unwrap().verdict();
    let resumed = ["--append-system-prompt", GUIDE, "--resume", "s-1"];
    let base = p3(&resumed, ok.clone());
    let m = v(&base, &word, P3_UP);
    c("p3", P3_UP, "no guide given to the resume", m, v(&p3(&["--resume", "s-1"], ok.clone()), &word, P3_UP), NotFound);
    c("p3", P3_UP, "another guide given to the resume", m, v(&p3(&["--append-system-prompt", "G", "--resume", "s-1"], ok.clone()), &word, P3_UP), NotFound);
    c("p3", P3_UP, "a session id beside it", m, v(&p3(&[&resumed[..], &["--session-id", "s-2"]].concat(), ok.clone()), &word, P3_UP), NotFound);
    c("p3", P3_UP, "a new session", m, v(&p3(&["--append-system-prompt", GUIDE, "--session-id", "s-2"], json!({"session": "s-2", "resumed": false})), &word, P3_UP), NotFound);
    c("p3", P3_UP, "up resumed with a guide", m, v(&p3(&resumed, json!({"session": "s-1", "resumed": true, "guide": "g"})), &word, P3_UP), NotFound);
    let m = v(&base, &word, P3_HELD);
    c("p3", P3_HELD, "the conversation lost", m, v(&base, &[("user".to_owned(), "What was the word?".to_owned())], P3_HELD), NotFound);
    c("p3", P3_HELD, "no call", m, v(&base, &[], P3_HELD), Unknown);

    // P4.
    let v = |g: &Got| judge_p4("s-1", g).verdict();
    let m = v(&p3(&["--session-id", "s-2"], json!({"session": "s-2", "resumed": false})));
    let mut down = p3(&["--resume", "s-1"], json!({}));
    down.rows.clear();
    c("p4", P4, "resumed: the binary exits before its handshake", m, v(&down), NotFound);
    c("p4", P4, "up on the old session", m, v(&p3(&["--session-id", "s-1"], json!({"session": "s-1", "resumed": false}))), NotFound);
    c("p4", P4, "no session id given, none up", m, v(&p3(&[], json!({"resumed": false}))), NotFound);
    c("p4", P4, "up on a session other than the one given", m, v(&p3(&["--session-id", "s-2"], json!({"session": "s-3", "resumed": false}))), NotFound);
    let mut never = made(vec![], vec![], vec![], vec![]);
    never.command = None;
    c("p4", P4, "no second command", m, v(&never), Unknown);

    // P5.
    let error = json!({"type": "assistant", "error": "server_error", "message": {"content": [{"type": "text", "text": "API Error: overloaded"}]}});
    let res = json!({"type": "result", "subtype": "success", "is_error": true, "errors": []});
    let p5 = |end: Value, st: &[&str], notices: Vec<&str>, unusable: bool| {
        let mut rows = vec![row(1, "turn", end, Some(&res))];
        rows.extend(notices.into_iter().map(|t| row(2, "notice", json!({"text": t, "level": "error", "show": true}), None)));
        if unusable {
            rows.push(row(3, "unusable", json!({}), None));
        }
        made(vec![error.clone(), res.clone()], vec![], rows, stated("act-p5", st))
    };
    let failed = json!({"phase": "ended", "how": "finished", "why": "failed"});
    let base = || p5(failed.clone(), &["begun", "not_done:no_output"], vec!["API Error: overloaded"], false);
    let v = |g: &Got, n: &str| judge_p5(g).into_iter().find(|p| p.name == n).unwrap().verdict();
    let m = v(&base(), P5_END);
    c("p5", P5_END, "the turn taken as completed", m, v(&p5(json!({"phase": "ended", "how": "finished"}), &["begun", "not_done:no_output"], vec!["API Error: overloaded"], false), P5_END), NotFound);
    c("p5", P5_END, "the CLI's message taken for output", m, v(&p5(failed.clone(), &["begun", "effect"], vec!["API Error: overloaded"], false), P5_END), NotFound);
    c("p5", P5_END, "marked unusable", m, v(&p5(failed.clone(), &["begun", "not_done:no_output"], vec!["API Error: overloaded"], true), P5_END), NotFound);
    c("p5", P5_END, "no result", m, v(&made(vec![error.clone()], vec![], vec![], vec![]), P5_END), Unknown);
    let m = v(&base(), P5_WORDS);
    c("p5", P5_WORDS, "two notices of the same words", m, v(&p5(failed.clone(), &["begun", "not_done:no_output"], vec!["API Error: overloaded"; 2], false), P5_WORDS), NotFound);
    c("p5", P5_WORDS, "words of workriver's own", m, v(&p5(failed.clone(), &["begun", "not_done:no_output"], vec!["the call failed"], false), P5_WORDS), NotFound);
    c("p5", P5_WORDS, "no message of the CLI", m, v(&made(vec![res.clone()], vec![], vec![], vec![]), P5_WORDS), Unknown);

    // P6.
    let words = "Auto mode could not check some actions Claude tried, so they did not run: Bash. [auto_mode_unchecked]";
    let res = json!({"type": "result", "subtype": "success", "is_error": true, "errors": [words]});
    let p6 = |frames: Vec<Value>, why: Option<&str>, shown: bool| {
        let mut end = json!({"phase": "ended", "how": "finished"});
        if let Some(w) = why {
            end["why"] = json!(w);
        }
        let mut rows = vec![row(1, "turn", end, Some(&res))];
        if shown {
            rows.push(row(2, "notice", json!({"text": words, "level": "error", "show": true}), Some(&res)));
        }
        made(frames, vec![], rows, vec![])
    };
    let v = |g: &Got| judge_p6(g).verdict();
    let m = v(&p6(vec![res.clone()], Some("failed"), true));
    c("p6", P6, "a completed turn", m, v(&p6(vec![res.clone()], None, true)), NotFound);
    c("p6", P6, "the words lost", m, v(&p6(vec![res.clone()], Some("failed"), false)), NotFound);
    c("p6", P6, "a request", m, v(&p6(vec![json!({"type": "control_request", "request": {"subtype": "can_use_tool"}}), res.clone()], Some("failed"), true)), NotFound);
    c("p6", P6, "no result marked an error", m, v(&made(vec![], vec![], vec![], vec![])), Unknown);
    // P6, the denial.
    let denied = json!({"type": "system", "subtype": "permission_denied", "tool_name": "Bash", "decision_reason": "Classifier unavailable", "message": "not run"});
    let p6d = |frames: Vec<Value>, text: &str, show: bool| made(frames, vec![], vec![row(1, "notice", json!({"text": text, "level": "warning", "show": show}), None)], vec![]);
    let v = |g: &Got| judge_p6_denied(g).verdict();
    let m = v(&p6d(vec![denied.clone()], "Bash: Classifier unavailable", true));
    c("p6", P6_DENIED, "the denial hidden", m, v(&p6d(vec![denied.clone()], "Bash: Classifier unavailable", false)), NotFound);
    c("p6", P6_DENIED, "words of workriver's own", m, v(&p6d(vec![denied.clone()], "a command was denied", true)), NotFound);
    c("p6", P6_DENIED, "no denial", m, v(&p6d(vec![], "Bash: Classifier unavailable", true)), Unknown);

    // P7.
    let p7 = |replies: Vec<Value>, settled: [&str; 3], ends: [&str; 3], made_: [bool; 3], kinds: [&str; 3]| {
        let mut rows = Vec::new();
        for (n, o) in P7_OPTIONS.iter().enumerate() {
            let seq = n as u64 * 10 + 1;
            let native = json!({"type": "control_request", "request_id": format!("r-{o}"), "request": {"subtype": "can_use_tool", "input": {"command": p7_command(o)}}});
            rows.push(row(seq, "request", json!({"request": seq, "kind": kinds[n], "summary": p7_command(o), "options": [{"id": "accept"}, {"id": "decline"}, {"id": "cancel"}], "native": native}), None));
            rows.push(row(seq + 1, "settled", json!({"request": seq, "how": settled[n]}), None));
            rows.push(row(seq + 2, "turn", json!({"phase": "ended", "how": ends[n]}), None));
        }
        let g = made(vec![], replies, rows, vec![]);
        (g, made_.to_vec())
    };
    let reply = |o: &str, response: Value| json!({"type": "control_response", "response": {"subtype": "success", "request_id": format!("r-{o}"), "response": response}});
    let ok_replies = || vec![
        reply("accept", json!({"behavior": "allow", "updatedInput": {"command": p7_command("accept")}})),
        reply("decline", json!({"behavior": "deny", "message": "The user declined this action."})),
        reply("cancel", json!({"behavior": "deny", "message": "The user declined this action.", "interrupt": true})),
    ];
    let answered = ["answered"; 3];
    let ends = ["finished", "finished", "interrupted"];
    let base = || p7(ok_replies(), answered, ends, [true, false, false], ["tool"; 3]);
    let v = |b: &(Got, Vec<bool>), n: &str| judge_p7(&b.0, &b.1).into_iter().find(|p| p.name == n).unwrap().verdict();
    let (pa, pd, pc) = (p7_point("accept"), p7_point("decline"), p7_point("cancel"));
    let m = v(&base(), &pa);
    let mut r = ok_replies();
    r[0]["response"]["response"] = json!({"behavior": "allow"});
    c("p7", &pa, "the input not given back", m, v(&p7(r, answered, ends, [true, false, false], ["tool"; 3]), &pa), NotFound);
    c("p7", &pa, "not run", m, v(&p7(ok_replies(), answered, ends, [false, false, false], ["tool"; 3]), &pa), NotFound);
    c("p7", &pa, "opened as a command", m, v(&p7(ok_replies(), answered, ends, [true, false, false], ["command", "tool", "tool"]), &pa), NotFound);
    c("p7", &pa, "no request", m, v(&(made(vec![], vec![], vec![], vec![]), vec![]), &pa), Unknown);
    let m = v(&base(), &pd);
    let mut r = ok_replies();
    r[1]["response"]["response"]["message"] = json!("");
    c("p7", &pd, "an empty message", m, v(&p7(r, answered, ends, [true, false, false], ["tool"; 3]), &pd), NotFound);
    c("p7", &pd, "run all the same", m, v(&p7(ok_replies(), answered, ends, [true, true, false], ["tool"; 3]), &pd), NotFound);
    c("p7", &pd, "withdrawn", m, v(&p7(ok_replies(), ["answered", "withdrawn", "answered"], ends, [true, false, false], ["tool"; 3]), &pd), NotFound);
    let m = v(&base(), &pc);
    let mut r = ok_replies();
    r[2]["response"]["response"].as_object_mut().unwrap().remove("interrupt");
    c("p7", &pc, "no interrupt", m, v(&p7(r, answered, ends, [true, false, false], ["tool"; 3]), &pc), NotFound);
    c("p7", &pc, "its end taken for a completion", m, v(&p7(ok_replies(), answered, ["finished"; 3], [true, false, false], ["tool"; 3]), &pc), NotFound);

    // P8.
    let qform = |multi: bool| json!({"questions": [{"id": "1", "multi": false, "other": true}, {"id": "2", "multi": multi, "other": true}]});
    let p8 = |form: Value, result: &str, how: &str| {
        let user = json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_p8", "content": result}]}});
        made(vec![user], vec![], vec![row(1, "request", json!({"request": 1, "kind": "question", "summary": "P8 colour? / P8 which parts?", "form": form}), None), row(2, "settled", json!({"request": 1, "how": how}), None)], vec![])
    };
    let said = "\"P8 colour?\"=\"my own words\" \"P8 which parts?\"=\"A, B\"";
    let v = |g: &Got| judge_p8(g).verdict();
    let m = v(&p8(qform(true), said, "answered"));
    c("p8", P8, "multi lost", m, v(&p8(qform(false), said, "answered")), NotFound);
    c("p8", P8, "the choices not joined", m, v(&p8(qform(true), "\"P8 colour?\"=\"my own words\" \"P8 which parts?\"=\"A\"", "answered")), NotFound);
    c("p8", P8, "the answers swapped", m, v(&p8(qform(true), "\"P8 colour?\"=\"A, B\" \"P8 which parts?\"=\"my own words\"", "answered")), NotFound);
    c("p8", P8, "withdrawn", m, v(&p8(qform(true), said, "withdrawn")), NotFound);
    c("p8", P8, "no request", m, v(&made(vec![], vec![], vec![], vec![])), Unknown);

    // P9.
    let cancel = json!({"type": "control_cancel_request", "request_id": "r-9"});
    let interrupt9 = json!({"type": "control_request", "request_id": "wr-2", "request": {"subtype": "interrupt"}});
    let p9 = |frames: Vec<Value>, written: Vec<Value>, how: &str, end: &str| {
        made(frames, written, vec![row(1, "request", json!({"request": 1, "kind": "tool", "native": {"request_id": "r-9"}}), None), row(2, "settled", json!({"request": 1, "how": how}), None), row(3, "turn", json!({"phase": "ended", "how": end}), None)], vec![])
    };
    let v = |g: &Got| judge_p9(g).verdict();
    let m = v(&p9(vec![cancel.clone()], vec![interrupt9.clone()], "withdrawn", "interrupted"));
    c("p9", P9, "no cancellation", m, v(&p9(vec![], vec![interrupt9.clone()], "withdrawn", "interrupted")), NotFound);
    c("p9", P9, "answered", m, v(&p9(vec![cancel.clone()], vec![interrupt9.clone()], "answered", "interrupted")), NotFound);
    c("p9", P9, "a reply written", m, v(&p9(vec![cancel.clone()], vec![interrupt9.clone(), json!({"type": "control_response"})], "withdrawn", "interrupted")), NotFound);
    c("p9", P9, "no interrupt", m, v(&p9(vec![cancel.clone()], vec![], "withdrawn", "interrupted")), NotFound);
    c("p9", P9, "no request", m, v(&made(vec![], vec![], vec![], vec![])), Unknown);

    // P10.
    for (resumed, between) in [(false, false), (false, true), (true, false), (true, true)] {
        let n = p10(resumed, between);
        let whole = [P10_SUMMARY, COMPACTED, GUIDE, P10_HOOKS[0], P10_HOOKS[1]].join(" ");
        let without = |word: &str| whole.replace(word, "");
        let calls = |own: &str| {
            let mut calls = vec!["the summary's"; if between { 2 } else { 1 }];
            calls.extend([own, whole.as_str()]);
            calls.into_iter().map(str::to_owned).collect::<Vec<_>>()
        };
        let g = |trigger: &str, st: &[&str], ends: u64| {
            let boundary = json!({"type": "system", "subtype": "compact_boundary", "compact_metadata": {"trigger": trigger}});
            made(vec![boundary], vec![user.clone()], (1..=ends).map(|i| row(i, "turn", json!({"phase": "ended"}), None)).collect(), stated("act-p10", st))
        };
        let v = |g: &Got, calls: &[String]| judge_p10(resumed, between, g, calls).verdict();
        let ok = || g("auto", &["begun", "effect"], 1);
        let m = v(&ok(), &calls(&whole));
        c("p10", &n, "no hook of ours", m, v(&ok(), &calls(&without(COMPACTED))), NotFound);
        c("p10", &n, "the guide lost", m, v(&ok(), &calls(&without(GUIDE))), NotFound);
        c("p10", &n, "ours in the place of the user's", m, v(&ok(), &calls(&without(P10_HOOKS[0]))), NotFound);
        c("p10", &n, "ours in the place of the project's", m, v(&ok(), &calls(&without(P10_HOOKS[1]))), NotFound);
        c("p10", &n, "a request later", m, v(&ok(), &[vec!["a request".to_owned()], calls(&whole)].concat()), NotFound);
        c("p10", &n, "the sentence before the compaction too", m, v(&ok(), &calls(&whole).into_iter().map(|c| c.replace("the summary's", COMPACTED)).collect::<Vec<_>>()), NotFound);
        c("p10", &n, "a turn of its own", m, v(&g("auto", &["begun", "effect"], 2), &calls(&whole)), NotFound);
        c("p10", &n, "the message with no output", m, v(&g("auto", &["begun", "not_done:no_output"], 1), &calls(&whole)), NotFound);
        c("p10", &n, "no request after the summary", m, v(&ok(), &["the summary's".to_owned()]), Unknown);
        c("p10", &n, "a compaction asked for", m, v(&g("manual", &["begun", "effect"], 1), &calls(&whole)), NotTriggered);
    }
    out
}
