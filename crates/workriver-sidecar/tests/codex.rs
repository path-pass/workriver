//! The Codex adapter and the real core, a step at a time, fed lines written here (sidecar.md
//! 14.1.3, the kind "Lines"). Each line is in a shape a checked point of `tests/codex_real.rs`
//! showed, or a measurement of delivery.md section 10, named in the case's doc. **A Lines case
//! is evidence of the adapter's rule, never of Codex**: for what the binary gives only by chance
//! or cannot be made to give (an order of two frames, a reply that never comes, an error of our
//! choosing). Each case's doc says the break in the adapter that turns it red.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use workriver_sidecar::adapter::Environment;
use workriver_sidecar::adapter::codex::Codex;
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::{FRAME, Row};
use workriver_sidecar::launch::{Guide, Launch};
use workriver_sidecar::protocol::{CloseOutcome, FromDaemon, ToDaemon, Why};
use workriver_sidecar::testing::{Rig, picture};

/// The version the handshake gives: recorded and read by no rule (14.1.3, "The version").
const VERSION: &str = "0.174.0";

/// The words of an expired sign-in, as the measurement captured them with codex-cli 0.174.0
/// (delivery.md section 10): with `codexErrorInfo: "unauthorized"`, the pair of 8.2.
const EXPIRED: &str = "Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.";

fn environment() -> Environment {
    Environment::new(vec![
        ("WORKRIVER_TOKEN".into(), "made-up-token".into()),
        ("WORKRIVER_AGENT".into(), "a7/1/000000000000".into()),
        ("WORKRIVER_HOME".into(), "/nonexistent/home".into()),
        ("WORKRIVER_PORT".into(), "1".into()),
        ("PATH".into(), "/sidecar/dir:/usr/bin:/bin".into()),
    ])
}

fn guide(hash: &str) -> Guide {
    Guide { hash: hash.into(), text: format!("GUIDE {hash}") }
}

struct Lines {
    r: Rig,
    _dir: Option<tempfile::TempDir>,
}

fn launch(resume: Option<&str>, guide: Option<Guide>) -> Launch {
    let mut l = workriver_sidecar::testing::launch(1, Path::new("/codex"), "ws://127.0.0.1:1/api/sidecar", Path::new("/work"));
    l.harness = "codex".into();
    l.resume = resume.map(str::to_owned);
    l.guide = guide;
    l
}

/// A rig of the Codex adapter, made directly, connected and with the harness started: the
/// adapter has written `initialize`.
fn rig(l: Launch) -> Lines {
    let dir = tempfile::tempdir().unwrap();
    let mut l = rig_on(&dir.path().join("output.sqlite"), l);
    l._dir = Some(dir);
    l
}

/// The same, on the file at `path`, which may hold earlier starts.
fn rig_on(path: &Path, l: Launch) -> Lines {
    let adapter = Box::new(Codex::new(&l, &environment()));
    let mut r = Rig::adapted(path, l, adapter);
    r.records = true;
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    Lines { r, _dir: None }
}

impl Lines {
    /// The calls written of `method`, in order.
    fn calls(&self, method: &str) -> Vec<Value> {
        self.r.written.iter().map(|(v, _)| v.clone()).filter(|v| v["method"] == method).collect()
    }

    /// The methods written, in order.
    fn methods(&self) -> Vec<String> {
        self.r.written.iter().map(|(v, _)| v["method"].as_str().unwrap_or_default().to_owned()).collect()
    }

    fn id(&self, method: &str) -> Value {
        self.calls(method).last().unwrap_or_else(|| panic!("no {method} written")).get("id").cloned().unwrap()
    }

    fn line(&mut self, v: Value) -> Vec<Effect> {
        self.r.harness(v)
    }

    fn reply(&mut self, method: &str, result: Value) -> Vec<Effect> {
        let id = self.id(method);
        self.line(json!({"id": id, "result": result}))
    }

    fn error(&mut self, method: &str, message: &str) -> Vec<Effect> {
        let id = self.id(method);
        self.line(json!({"id": id, "error": {"code": -32600, "message": message}}))
    }

    /// The handshake's reply, as M1 showed it: `userAgent` `<client>/<version> (...)`.
    fn hello(&mut self, version: &str) {
        self.reply("initialize", json!({"userAgent": format!("workriver/{version} (Mac OS 26.0.0; arm64)"), "codexHome": "/c", "platformFamily": "unix", "platformOs": "macos"}));
    }

    /// Up on a new thread `th1`, of `version`.
    fn up(&mut self, version: &str) {
        self.hello(version);
        self.reply("thread/start", thread("th1"));
    }

    fn flush(&mut self) {
        self.r.step(Input::Timer(Timer::Flush));
    }

    /// The core's minute (8.2).
    fn minute(&mut self) {
        self.r.step(Input::Timer(Timer::Minute));
    }

    fn rows(&self, kind: &str) -> Vec<Row> {
        self.r.rows().into_iter().filter(|r| r.kind == kind).collect()
    }

    fn notices(&self) -> Vec<Value> {
        self.rows("notice").into_iter().map(|r| r.body).collect()
    }

    /// A message from the user, given.
    fn prompt(&mut self, id: &str, text: &str) {
        self.r.give(vec![workriver_sidecar::testing::prompt(id, 1, text)]);
    }

    /// The last word stated of entry `id`.
    fn state(&self, id: &str) -> String {
        self.r.states(id).pop().unwrap_or_default()
    }

    /// The reply to the last `turn/start`, naming `turn`.
    fn started_as(&mut self, turn: &str) {
        self.reply("turn/start", json!({"turn": {"id": turn, "items": [], "status": "inProgress"}}));
    }

    /// The harness's death, as the host reports it.
    fn dies(&mut self) {
        self.r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::ZERO, leader_gone: true });
    }
}

/// A reply to `thread/start` or `thread/resume` (M1's shape: the thread, its model, the mode).
fn thread(id: &str) -> Value {
    json!({"thread": {"id": id}, "model": "gpt-6.2-sol", "approvalPolicy": "on-request", "approvalsReviewer": "user", "sandbox": {"type": "workspaceWrite"}, "cwd": "/work", "modelProvider": "scripted"})
}

fn nf(method: &str, params: Value) -> Value {
    json!({"method": method, "params": params})
}

/// The echo (M2's shape): the user's item with the entry's id, in `turn`.
fn echo(stage: &str, entry: &str, turn: &str) -> Value {
    nf(&format!("item/{stage}"), json!({"threadId": "th1", "turnId": turn, "item": {"type": "userMessage", "id": format!("u-{entry}"), "clientId": entry, "content": []}}))
}

fn started(turn: &str) -> Value {
    nf("turn/started", json!({"threadId": "th1", "turn": {"id": turn, "items": [], "status": "inProgress"}}))
}

fn completed(turn: &str, status: &str) -> Value {
    nf("turn/completed", json!({"threadId": "th1", "turn": {"id": turn, "items": [], "status": status, "error": if status == "failed" { json!({"message": "the scripted failure"}) } else { Value::Null }}}))
}

fn item(stage: &str, turn: &str, item: Value) -> Value {
    nf(&format!("item/{stage}"), json!({"threadId": "th1", "turnId": turn, "item": item}))
}

/// An item of the model starting in `turn`.
fn spoke(turn: &str) -> Value {
    item("started", turn, json!({"type": "agentMessage", "id": format!("msg-{turn}"), "text": ""}))
}

fn state_rows(l: &Lines) -> Vec<String> {
    l.rows("state").into_iter().map(|r| r.body["state"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The error of `turn`, `error` as Codex's `error` notification carries it (M12's shape; the
/// expiry's as delivery.md section 10 captured it).
fn error_of(turn: &str, error: Value) -> Value {
    nf("error", json!({"threadId": "th1", "turnId": turn, "willRetry": false, "error": error}))
}

/// That turn's end, failed with the same error.
fn failed_with(turn: &str, error: Value) -> Value {
    nf("turn/completed", json!({"threadId": "th1", "turn": {"id": turn, "items": [], "status": "failed", "error": error}}))
}

fn expired() -> Value {
    json!({"message": EXPIRED, "codexErrorInfo": "unauthorized", "additionalDetails": null})
}

fn usage_limit() -> Value {
    json!({"message": "scripted quota", "codexErrorInfo": "usageLimitExceeded"})
}

/// The prompt last written runs in `turn`: the reply, the echo, the error of the list, and
/// the turn's end, failed with it, before any item of the model.
fn fails(l: &mut Lines, entry: &str, turn: &str, error: Value) {
    l.started_as(turn);
    l.line(echo("started", entry, turn));
    l.line(error_of(turn, error.clone()));
    l.line(failed_with(turn, error));
}

// ---- T1 ---------------------------------------------------------------------------------

/// T1 (Lines; M1's and M19's shapes). A resume, then a start: both calls carry the folder,
/// the mode's three parameters, the five of the value the adapter was made with and the guide
/// as developer instructions; the resume `excludeTurns`; `Up` names the start's guide. A resume
/// Codex refuses falls back to a new thread, `resumed: false`. Red: the resume's failure taken
/// for a failed start; the environment or the guide (M24) given at the start and not at the
/// resume.
#[test]
fn t1_a_failed_resume_falls_back_to_a_new_thread() {
    let mut l = rig(launch(Some("th-old"), Some(guide("g1"))));
    assert_eq!(l.calls("initialize").len(), 1);
    l.hello(VERSION);
    assert_eq!(l.r.written.iter().filter(|(v, _)| v["method"] == "initialized" && v.get("id").is_none()).count(), 1);
    let resume = l.calls("thread/resume").pop().unwrap();
    assert_eq!(resume["params"]["threadId"], "th-old");
    assert_eq!(resume["params"]["excludeTurns"], true);
    l.error("thread/resume", "no rollout found for thread id th-old");
    assert!(l.rows("launch").is_empty(), "a failed resume is not up");
    assert!(!l.r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })), "nor a failed launch");
    let start = l.calls("thread/start").pop().unwrap();
    for call in [&resume, &start] {
        let p = &call["params"];
        assert_eq!(p["developerInstructions"], "GUIDE g1", "{}", call["method"]);
        assert_eq!((p["cwd"].as_str(), p["sandbox"].as_str(), p["approvalPolicy"].as_str(), p["approvalsReviewer"].as_str()), (Some("/work"), Some("workspace-write"), Some("on-request"), Some("auto_review")));
        let set = &p["config"]["shell_environment_policy.set"];
        for (n, v) in environment().vars() {
            assert_eq!(set[n], json!(v), "{n} in {}", call["method"]);
        }
    }
    l.reply("thread/start", thread("th-new"));
    let launch = &l.rows("launch")[0].body;
    assert_eq!((launch["session"].as_str(), launch["resumed"].as_bool(), launch["guide"].as_str(), launch["version"].as_str(), launch["model"].as_str()), (Some("th-new"), Some(false), Some("g1"), Some(VERSION), Some("gpt-6.2-sol")));
}

/// T1 (Lines). A resume Codex takes is up on that thread, `resumed: true`, and reports no
/// guide: until a compaction the thread holds its old one (M24). Every agent runs under `auto`,
/// the reviewer `auto_review` (5.1). Red: a guide reported of a resumed session; another
/// reviewer at the resume.
#[test]
fn t1_a_resume_is_up_on_its_thread_with_no_guide() {
    let mut l = rig(launch(Some("th-old"), Some(guide("g1"))));
    l.hello(VERSION);
    assert_eq!(l.calls("thread/resume")[0]["params"]["approvalsReviewer"], "auto_review");
    l.reply("thread/resume", thread("th-old"));
    let launch = &l.rows("launch")[0].body;
    assert_eq!((launch["session"].as_str(), launch["resumed"].as_bool()), (Some("th-old"), Some(true)));
    assert!(launch.get("guide").is_none());
    assert!(l.calls("thread/start").is_empty());
}

/// T1 (Lines; M23). The launch's model is in the resume, and in the start a refused resume falls
/// back to; a launch that names none names none in either, and one with no guide gives none. Red:
/// the model at the start alone, so that a thread resumed with another goes on with the one
/// before.
#[test]
fn t1_a_resume_names_the_model_of_its_launch() {
    for model in [Some("gpt-other"), None] {
        let mut asked = launch(Some("th-old"), None);
        asked.model = model.map(str::to_owned);
        let mut l = rig(asked);
        l.hello(VERSION);
        l.error("thread/resume", "no rollout found for thread id th-old");
        for call in ["thread/resume", "thread/start"] {
            assert_eq!(l.calls(call)[0]["params"].get("model").and_then(Value::as_str), model, "{call}");
            assert!(l.calls(call)[0]["params"].get("developerInstructions").is_none(), "{call}");
        }
    }
}

/// T1 (Lines; the error's shape is the one F0 runs 6 and 7 saw, baseline only). An error reply
/// to `thread/start` is the launch's failure, its reason Codex's message, whole, whatever it
/// says. Red: a reason of workriver's own in the place of Codex's; a start not ended.
#[test]
fn t1_a_refused_start_is_the_launchs_failure_in_codexs_words() {
    let mut l = rig(launch(None, None));
    l.hello(VERSION);
    let words = "failed to load configuration: legacy profile = \"x\" config is no longer supported; use --profile x with x.config.toml instead";
    let effects = l.error("thread/start", words);
    assert!(effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert!(l.rows("launch").is_empty());
    assert_eq!(l.notices(), vec![json!({"text": words, "level": "error"})]);
}

// ---- T2, T3 -----------------------------------------------------------------------------

/// T2 (Lines; M2's shapes: the reply to `turn/start`, the echo at `item/started` and at
/// `item/completed`). A message ends at the model's first output, never at what confirms its
/// write (5.2, decision 180): the reply and no echo; the echo first, then the reply; the reply
/// first, then the echo. Each names the harness turn (a stop can be begun), and the message is
/// still `begun` after both; the first item of the model makes it `effect`, once. Evidence of
/// the adapter's rule, never of Codex. Red: a result at the echo or at the reply; no turn named
/// when no echo comes.
#[test]
fn t2_the_echo_and_the_reply_name_the_turn_and_end_nothing() {
    let reply = json!({"turn": {"id": "t1", "items": [], "status": "inProgress"}});
    for order in ["reply alone", "echo first, at item/started", "echo first, at item/completed", "reply first"] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        let sent = l.calls("turn/start").pop().unwrap();
        assert_eq!(sent["params"], json!({"threadId": "th1", "input": [{"type": "text", "text": "hello"}], "clientUserMessageId": "p1"}));
        let (first, second): (Value, Option<Value>) = match order {
            "reply alone" => (json!({"id": l.id("turn/start"), "result": reply.clone()}), None),
            "echo first, at item/started" => (echo("started", "p1", "t1"), Some(json!({"id": l.id("turn/start"), "result": reply.clone()}))),
            "echo first, at item/completed" => (echo("completed", "p1", "t1"), Some(json!({"id": l.id("turn/start"), "result": reply.clone()}))),
            _ => (json!({"id": l.id("turn/start"), "result": reply.clone()}), Some(echo("started", "p1", "t1"))),
        };
        l.line(first);
        if let Some(second) = second {
            l.line(second);
        }
        assert_eq!(l.state("p1"), "begun", "{order}: no result at the echo or the reply");
        l.line(spoke("t1"));
        l.line(item("started", "t1", json!({"type": "reasoning", "id": "rs2", "summary": []})));
        assert_eq!(l.r.states("p1"), vec!["begun", "effect"], "{order}: effect at the model's first output, once");
        l.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
        assert_eq!(l.calls("turn/interrupt").pop().unwrap()["params"], json!({"threadId": "th1", "turnId": "t1"}), "{order}");
    }
}

/// T3 (Lines). A delivery given twice is written once: the core asks the adapter once, and the
/// adapter writes one call for it. Red: an adapter that writes a prompt's call more than once.
#[test]
fn t3_a_delivery_given_twice_is_written_once() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.prompt("p1", "hello");
    assert_eq!(l.calls("turn/start").len(), 1);
}

// ---- T4 ---------------------------------------------------------------------------------

/// T4 (Lines; M2's join: the reply to a `turn/start` written while a turn runs names that
/// turn). The race of 5.3: the message is written while the agent is free, and Codex has
/// started a turn of its own meanwhile; the reply and the echo name that turn, and the first
/// item of the model begun in it after the write is the message's `effect`. Evidence of the
/// adapter's rule (the order of the frames is chosen here), never of Codex. Red: the join
/// named in another turn than the running one; no result for a message that joined.
#[test]
fn t4_a_prompt_that_joins_a_turn_codex_started_takes_effect_at_its_next_item() {
    for first in ["reply", "echo"] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "join");
        l.line(started("t9"));
        let reply = json!({"id": l.id("turn/start"), "result": {"turn": {"id": "t9", "items": [], "status": "inProgress"}}});
        let lines = if first == "reply" { [reply, echo("completed", "p1", "t9")] } else { [echo("completed", "p1", "t9"), reply] };
        for line in lines {
            l.line(line);
        }
        assert_eq!(l.state("p1"), "begun", "{first}");
        l.line(spoke("t9"));
        assert_eq!(l.state("p1"), "effect", "{first}");
        assert_eq!(l.r.last("p1").unwrap().turn, Some(1), "{first}: in the running turn's span");
    }
}

/// 5.3 (Lines; M22's order): a message the agent asked for is written into its running turn.
/// The reply names that turn at once, while the request before still speaks; the echo comes
/// when Codex takes the message into the next one. Red: `effect` at what the request before
/// said after the reply; the message held for the turn's end.
#[test]
fn a_message_asked_for_joins_the_turn_and_is_effect_after_its_echo() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "work");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(spoke("t1"));
    l.r.give(vec![workriver_sidecar::testing::asked_for("p2", 2, 1, "blue")]);
    assert_eq!(l.calls("turn/start").len(), 2);
    l.started_as("t1");
    l.line(item("started", "t1", json!({"type": "commandExecution", "id": "c1", "command": "ls"})));
    assert_eq!(l.state("p2"), "begun", "of the request before");
    l.line(echo("started", "p2", "t1"));
    l.line(echo("completed", "p2", "t1"));
    assert_eq!(l.state("p2"), "begun");
    l.line(spoke("t1"));
    assert_eq!(l.r.states("p2"), vec!["begun", "effect"]);
    assert_eq!(l.r.last("p2").unwrap().turn, Some(1), "in the running turn's span");
}

/// 5.2 (Lines; the order chosen here): the evidence is of the harness turn the message is in.
/// The reply and the echo name `t1` for `p1`; Codex then starts `t2` (5.4). `t2`'s first item,
/// its error of the list and its failed end leave `p1` begun; `t1`'s first item is `p1`'s
/// `effect`. Evidence of the adapter's and the core's rule, never of Codex. Red: another turn's
/// output, error or end taken for the message's.
#[test]
fn another_turn_s_output_error_and_end_are_not_the_message_s() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(started("t2"));
    l.line(spoke("t2"));
    assert_eq!(l.state("p1"), "begun", "t2's first item");
    l.line(error_of("t2", usage_limit()));
    assert_eq!(l.state("p1"), "begun", "t2's error of the list");
    l.line(failed_with("t2", usage_limit()));
    assert_eq!(l.state("p1"), "begun", "t2's end");
    l.line(spoke("t1"));
    assert_eq!(l.r.states("p1"), vec!["begun", "effect"], "t1's first item");
}

/// 5.2 (Lines; the orders chosen here): the message's harness turn is the one its own frames
/// name, the reply to its write or its echo, never a turn the harness announced in between.
/// After `p1`'s write Codex announces `t9`; the reply and the echo name `t1` for `p1`. Both
/// interleavings: `t9` announced before `p1`'s reply, and after it. `t9`'s first item leaves
/// `p1` begun; `t1`'s is its `effect`. And a write nothing ever names: `t9` announced, its item
/// and its end leave `p1` begun, and what ends it is the harness's death (`unknown`), as every
/// begun entry without its evidence. Evidence of the adapter's and the core's rule, never of
/// Codex. Red: the first turn announced after the write taken for the message's.
#[test]
fn the_message_s_turn_is_the_one_its_reply_or_echo_names() {
    for t9_first in [true, false] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        if t9_first {
            l.line(started("t9"));
        }
        l.started_as("t1");
        if !t9_first {
            l.line(started("t9"));
        }
        l.line(echo("started", "p1", "t1"));
        l.line(spoke("t9"));
        assert_eq!(l.state("p1"), "begun", "t9 first: {t9_first}: t9's first item");
        l.line(spoke("t1"));
        assert_eq!(l.r.states("p1"), vec!["begun", "effect"], "t9 first: {t9_first}: t1's first item");
    }
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.line(started("t9"));
    l.line(spoke("t9"));
    l.line(completed("t9", "completed"));
    assert_eq!(l.state("p1"), "begun", "named by no frame of its own: t9 ends nothing of it");
    l.dies();
    assert_eq!(l.r.states("p1"), vec!["begun", "unknown"]);
}

// ---- T5 ---------------------------------------------------------------------------------

/// T5 (Lines; the replies' shapes as M2 and M18 gave them, the order chosen here). A stop: its
/// result is `effect` at the interrupt's write, and its replies, `{}` and "no active turn to
/// interrupt", settle nothing (5.2). The interrupt's reply after the turn's end, and a
/// `turn/start` reply after its turn ended, run nothing again: the turn is named once per id.
/// Evidence of the adapter's rule, never of Codex. Red: a result given at the reply to the
/// interrupt; the late reply naming the turn again.
#[test]
fn t5_a_stop_and_late_replies() {
    for reply in [json!({"result": {}}), json!({"error": {"code": -32600, "message": "no active turn to interrupt"}})] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.started_as("t1");
        l.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
        assert_eq!(l.calls("turn/interrupt").len(), 1);
        let mut r = reply.clone();
        r["id"] = l.id("turn/interrupt");
        l.line(r);
        assert_eq!(l.state("s1"), "begun", "{reply}: no result at the reply");
        l.r.wrote("s1");
        assert_eq!(l.state("s1"), "effect", "{reply}: at the interrupt's write");
        l.line(completed("t1", "interrupted"));
        assert_eq!(l.r.states("s1").iter().filter(|s| *s == "effect").count(), 1);
    }
    // The interrupt's reply after the turn's end.
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    l.line(completed("t1", "interrupted"));
    let before = state_rows(&l);
    l.reply("turn/interrupt", json!({}));
    assert_eq!(state_rows(&l), before, "nothing runs again");
    // The prompt's reply after its turn ended.
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.line(started("t1"));
    l.line(echo("started", "p1", "t1"));
    l.line(completed("t1", "completed"));
    let before = state_rows(&l);
    assert_eq!(before.last().map(String::as_str), Some("idle"));
    l.started_as("t1");
    l.line(started("t1"));
    assert_eq!(state_rows(&l), before, "nothing runs again");
    assert_eq!(l.rows("turn").iter().filter(|r| r.body["phase"] == "started").count(), 1);
    assert_eq!(l.r.states("p1"), vec!["begun", "not_done:no_output"]);
}

// ---- T6 ---------------------------------------------------------------------------------

/// T6 (Lines; the notifications' shapes as Codex's schema has them: no point measured usage).
/// A turn with three usage notifications and two diffs: the last of each in the `turn` row;
/// an interrupted end; a failed one, `finished` with `why: failed` and its error a notice. Red:
/// usage read from `turn/completed`, or an earlier one kept; a failed turn without its `why`.
#[test]
fn t6_the_end_has_the_last_usage_and_diff() {
    for (status, how) in [("completed", "finished"), ("interrupted", "interrupted"), ("failed", "finished")] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.line(started("t1"));
        l.line(echo("started", "p1", "t1"));
        for n in 1..=3 {
            l.line(nf("thread/tokenUsage/updated", json!({"threadId": "th1", "turnId": "t1", "tokenUsage": {"total": {"totalTokens": n}}})));
        }
        for d in ["diff one", "diff two"] {
            l.line(nf("turn/diff/updated", json!({"threadId": "th1", "turnId": "t1", "diff": d})));
        }
        l.line(completed("t1", status));
        let end = l.rows("turn").into_iter().find(|r| r.body["phase"] == "ended").unwrap().body;
        assert_eq!(end["usage"], json!({"total": {"totalTokens": 3}}), "{status}");
        assert_eq!(end["diff"], "diff two");
        assert_eq!(end["how"].as_str(), Some(how), "{status}: a failed turn counts as finished");
        assert_eq!(end["why"].as_str(), (status == "failed").then_some("failed"), "{status}: a failed turn says why");
        let why = l.r.turn_ends().iter().find_map(|f| match f {
            ToDaemon::TurnEnded { why, .. } => Some(*why),
            _ => None,
        });
        assert_eq!(why, Some((status == "failed").then_some(Why::Failed)), "{status}: and its frame to the daemon");
        let failed = l.notices().into_iter().filter(|n| n["text"] == "the scripted failure").count();
        assert_eq!(failed, usize::from(status == "failed"));
    }
}

// Compaction (Lines). The item is from codex_real's compaction_at_the_automatic_limit
// on 0.179.0. The deprecated notification is from its schema. The mixed orders are ours.
fn compaction(stage: &str, turn: &str, id: &str) -> Value {
    let mut line = item(stage, turn, json!({"type": "contextCompaction", "id": id}));
    line["params"][format!("{stage}AtMs")] = json!(if stage == "started" { 10 } else { 20 });
    line
}

fn compacted(turn: &str) -> Value {
    nf("thread/compacted", json!({"threadId": "th1", "turnId": turn}))
}

fn compacting() -> Lines {
    let mut l = rig(launch(None, None));
    l.up("0.179.0");
    l.prompt("p1", "Next.");
    l.started_as("t1");
    l.line(started("t1"));
    l.line(echo("started", "p1", "t1"));
    l
}

fn check_compactions(l: &mut Lines, count: usize) {
    l.flush();
    assert_eq!((l.rows("compacted").len(), l.rows("other").len()), (count, 0), "(compacted, other)");
    assert_eq!(l.r.sent.iter().filter(|f| matches!(f, ToDaemon::Compacted { .. })).count(), count);
}

/// Red if the item counts at its start, becomes other, or marks the message as having an effect.
#[test]
fn compaction_item_counts_at_completion_without_changing_the_turn() {
    let mut l = compacting();
    l.line(compaction("started", "t1", "c1"));
    check_compactions(&mut l, 0);
    l.line(compaction("completed", "t1", "c1"));
    check_compactions(&mut l, 1);
    assert_eq!(l.state("p1"), "begun");
    l.line(spoke("t1"));
    l.line(item("completed", "t1", json!({"type": "agentMessage", "id": "msg-t1", "text": "OK"})));
    l.line(completed("t1", "completed"));
    assert_eq!(l.state("p1"), "effect");
    assert!(matches!(l.r.turn_ends()[..], [ToDaemon::TurnEnded { why: None, .. }]));
    check_compactions(&mut l, 1);
}

/// Control. Red if the adapter drops the legacy notification or combines two of them.
#[test]
fn compaction_notification_alone_still_counts() {
    let mut l = compacting();
    l.line(compacted("t1"));
    check_compactions(&mut l, 1);
    l.line(compacted("t1"));
    check_compactions(&mut l, 2);
}

/// Red if the legacy notification counts again after the completed item.
#[test]
fn compaction_item_then_notification_counts_once() {
    let mut l = compacting();
    l.line(compaction("completed", "t1", "c1"));
    l.line(compacted("t1"));
    check_compactions(&mut l, 1);
}

/// Red if the completed item counts again after the legacy notification.
#[test]
fn compaction_notification_then_item_counts_once() {
    let mut l = compacting();
    l.line(compaction("started", "t1", "c1"));
    l.line(compacted("t1"));
    check_compactions(&mut l, 1);
    l.line(compaction("completed", "t1", "c1"));
    check_compactions(&mut l, 1);
}

/// Control. Red if the adapter counts the start of an item that never completes.
#[test]
fn compaction_left_unfinished_when_the_turn_fails_does_not_count() {
    let mut l = compacting();
    l.line(compaction("started", "t1", "c1"));
    l.line(completed("t1", "failed"));
    check_compactions(&mut l, 0);
}

/// Red if a report in one turn cancels a report in the next.
#[test]
fn compactions_in_different_turns_count_even_when_the_form_changes() {
    let mut l = compacting();
    l.line(compacted("t1"));
    l.line(completed("t1", "completed"));
    l.line(started("t2"));
    l.line(compaction("completed", "t2", "c2"));
    check_compactions(&mut l, 2);
}

/// Red if a compaction of another thread, a sub-agent's, counts as ours or cancels one of ours.
#[test]
fn a_compaction_of_another_thread_neither_counts_nor_pairs_with_ours() {
    let mut l = compacting();
    l.line(sub(compacted("t1")));
    l.line(sub(compaction("completed", "t1", "c0")));
    check_compactions(&mut l, 0);
    l.line(compaction("completed", "t1", "c1"));
    check_compactions(&mut l, 1);
}

/// Red if a flag per turn loses the second item or the notification counts a third time.
#[test]
fn compaction_items_in_one_turn_count_separately_despite_a_legacy_report() {
    let mut l = compacting();
    for id in ["c1", "c2"] {
        l.line(compaction("completed", "t1", id));
    }
    l.line(compacted("t1"));
    check_compactions(&mut l, 2);
}

// The sentence after a compaction (5.4, Lines). The echo's shape is from codex_real's t14 on
// 0.179.0, the refusal's words too.
const REMINDER: &str = "Your context was compacted. Before you go on, run `workriver brief`: what it says holds now, not what the summary kept of it.";

/// The reminders written: the parameters of each `turn/steer`.
fn reminders(l: &Lines) -> Vec<Value> {
    l.calls("turn/steer").into_iter().map(|mut v| v["params"].take()).collect()
}

fn reminder(turn: &str) -> Value {
    json!({"threadId": "th1", "expectedTurnId": turn, "input": [{"type": "text", "text": REMINDER}]})
}

/// One reminder for each compaction, with the line that makes it count, naming its turn. Red:
/// written at the item's start, so before there is a summary; for a turn of its own
/// (`turn/start`); twice for the two forms of one compaction, or not at all when the
/// notification came first and the item no longer counts; with an id, as a message of ours.
#[test]
fn a_compaction_is_followed_by_one_reminder() {
    let item = |stage| compaction(stage, "t1", "c1");
    for (order, lines) in [
        ("the item", vec![(item("started"), 0), (item("completed"), 1), (compaction("completed", "t1", "c2"), 2)]),
        ("the item first", vec![(item("completed"), 1), (compacted("t1"), 1)]),
        ("the notification first", vec![(item("started"), 0), (compacted("t1"), 1), (item("completed"), 1)]),
    ] {
        let mut l = compacting();
        for (line, count) in lines {
            l.line(line);
            assert_eq!(reminders(&l), vec![reminder("t1"); count], "{order}");
        }
        assert_eq!(l.calls("turn/start").len(), 1, "{order}");
    }
}

/// A compaction of another thread, a sub-agent's, is not followed by one, in either form; ours
/// beside it still is. Red: the entrance that takes no notice of the thread (5.2).
#[test]
fn a_compaction_of_another_thread_is_followed_by_no_reminder() {
    let mut l = compacting();
    for f in [started("s1"), compaction("started", "s1", "c1"), compaction("completed", "s1", "c1"), started("s2"), compacted("s2")] {
        l.line(sub(f));
        assert_eq!(reminders(&l), [json!(null); 0]);
    }
    l.line(compaction("completed", "t1", "c2"));
    assert_eq!(reminders(&l), [reminder("t1")]);
}

/// A reminder is no delivery. Codex's reply to it, a success or the refusal once the turn has
/// ended, gives nothing but its frame and is not answered by another write; its echo, which has
/// no id, ends no message and is none's evidence; the message under way ends as it would
/// have. Red: the refusal shown, or taken for the message's; the reminder written again; the
/// echo taken for the message's effect; a frame lost.
#[test]
fn a_reminder_changes_nothing_else() {
    for refused in [false, true] {
        let mut l = compacting();
        l.line(compaction("completed", "t1", "c1"));
        assert_eq!(reminders(&l).len(), 1);
        l.flush();
        let (written, from) = (l.methods(), l.r.rows().len());
        if refused {
            l.error("turn/steer", "no active turn to steer");
        } else {
            l.reply("turn/steer", json!({"turnId": "t1"}));
            for stage in ["started", "completed"] {
                l.line(item(stage, "t1", json!({"type": "userMessage", "id": "u-steer", "clientId": null, "content": [{"type": "text", "text": REMINDER}]})));
            }
        }
        l.flush();
        let rows = l.r.rows().split_off(from);
        assert_eq!(rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(), vec![FRAME; if refused { 1 } else { 3 }], "refused {refused}: their frames and no other row");
        assert_eq!((l.state("p1").as_str(), l.methods()), ("begun", written.clone()), "refused {refused}");
        l.line(spoke("t1"));
        assert_eq!(l.state("p1"), "effect", "refused {refused}");
        l.line(completed("t1", "completed"));
        assert_eq!(l.methods(), written, "refused {refused}");
        assert!(l.notices().is_empty(), "refused {refused}");
    }
}

// ---- T7 ---------------------------------------------------------------------------------

/// T7 (Lines; M12's shapes for the error and the refused read; the read's success shape is the
/// schema's, no point). `unusable` `quota` before the turn's end, the message to do again; the
/// adapter reads nothing by itself, at the error or at a push of the limits; at the core's
/// minute one `account/rateLimits/read`; no `usable` at a refused read, nor at
/// `ordinaryUsageAllowed` `false` or null; `usable` at `true` alone, and the message written
/// again. Red: a read at the error or at the push; `usable` from a window below 100, or from a
/// refused read.
#[test]
fn t7_the_quota_and_what_says_it_is_back() {
    let read = |allowed: Value| json!({"rateLimits": {"primary": {"usedPercent": 40, "resetsAt": 1}}, "ordinaryUsageAllowed": allowed});
    for (answer, back) in [(None, false), (Some(read(json!(false))), false), (Some(read(Value::Null)), false), (Some(read(json!(true))), true)] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.started_as("t1");
        l.line(echo("started", "p1", "t1"));
        l.line(error_of("t1", usage_limit()));
        l.line(nf("account/rateLimits/updated", json!({"rateLimits": {"primary": {"usedPercent": 100}}})));
        l.line(failed_with("t1", usage_limit()));
        assert!(l.calls("account/rateLimits/read").is_empty(), "{answer:?}: the adapter reads nothing by itself");
        let rows = l.r.rows();
        let u = rows.iter().position(|r| r.kind == "unusable").expect("an unusable row");
        assert_eq!((rows[u].body["reason"].as_str(), rows[u].body["text"].as_str()), (Some("quota"), Some("scripted quota")));
        let e = rows.iter().position(|r| r.kind == "turn" && r.body["phase"] == "ended").unwrap();
        assert!(u < e, "unusable, then the turn's end");
        assert_eq!(l.state("p1"), "todo");
        l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
        l.minute();
        assert_eq!(l.calls("account/rateLimits/read").len(), 1, "{answer:?}: one read at the minute");
        match &answer {
            None => l.error("account/rateLimits/read", "codex account authentication required to read rate limits"),
            Some(a) => l.reply("account/rateLimits/read", a.clone()),
        };
        assert_eq!(!l.rows("usable").is_empty(), back, "{answer:?}");
        assert_eq!(l.calls("turn/start").len(), 1 + usize::from(back), "{answer:?}: written again only when usable");
    }
}

// ---- T11 --------------------------------------------------------------------------------

/// T11 (Lines; M12's shapes; built at the merge with part (h)'s core): the look once a minute,
/// on Codex (8.2). A message's turn fails with the usage error before any item of the model,
/// with a second message to do behind it; the minute, three times: the read answers `false`,
/// then is refused, then answers `true`. Expected: the first message to do again; `unusable`
/// then `turn_ended`; at each minute one `account/rateLimits/read` and nothing else; at `true`
/// `usable` and one `turn/start` of the first message's id; the second follows by the order.
/// Red: a `turn/start` at a minute for `quota` (tried in the place of asked); the note ended by
/// the timer; the message ended `no_output` at the failed turn; a new id for it.
#[test]
fn t11_the_look_once_a_minute_on_codex() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.r.give(vec![workriver_sidecar::testing::prompt("p1", 1, "first"), workriver_sidecar::testing::prompt("p2", 2, "second")]);
    fails(&mut l, "p1", "t1", usage_limit());
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    assert_eq!((l.state("p1"), l.state("p2")), ("todo".into(), "todo".into()));
    let sent: Vec<&ToDaemon> = l.r.sent.iter().filter(|f| matches!(f, ToDaemon::Unusable { .. } | ToDaemon::TurnEnded { .. })).collect();
    assert!(matches!(sent[..], [ToDaemon::Unusable { .. }, ToDaemon::TurnEnded { why: Some(Why::Failed), .. }]), "{sent:?}");
    for answer in [Some(json!({"ordinaryUsageAllowed": false})), None, Some(json!({"ordinaryUsageAllowed": true}))] {
        let before = l.r.written.len();
        l.minute();
        assert_eq!(l.methods()[before..], ["account/rateLimits/read"], "{answer:?}: one read at the minute and nothing else");
        match &answer {
            None => l.error("account/rateLimits/read", "codex account authentication required to read rate limits"),
            Some(a) => l.reply("account/rateLimits/read", a.clone()),
        };
    }
    assert_eq!(l.rows("usable").len(), 1);
    let starts = l.calls("turn/start");
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1]["params"]["clientUserMessageId"], "p1", "the first message, by its own id");
    l.started_as("t2");
    l.line(spoke("t2"));
    l.line(completed("t2", "completed"));
    assert_eq!(l.state("p1"), "effect");
    assert_eq!(l.calls("turn/start")[2]["params"]["clientUserMessageId"], "p2", "the second by the order");
}

// ---- T12 --------------------------------------------------------------------------------

/// T12 (Lines; M2's and M3's shapes; through the real core of part (h)): what ends a message
/// (5.2; decision 180). The `turn/start` reply, `turn/started` and the echo, then the turn
/// completes with no item of the model: `not_done`, `no_output`. The same, then an item starts:
/// `effect` at the item's start, with the turn. An item of each kind the adapter counts; the
/// `userMessage` item and an approval for a command, which it does not. Red: a result at the
/// echo or at the reply; `effect` at the turn's end; the `userMessage` item counted.
#[test]
fn t12_what_ends_a_message() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(started("t1"));
    l.line(echo("started", "p1", "t1"));
    l.line(echo("completed", "p1", "t1"));
    l.line(completed("t1", "completed"));
    assert_eq!(l.r.states("p1"), vec!["begun", "not_done:no_output"]);
    let kinds = [
        json!({"type": "agentMessage", "id": "i", "text": ""}),
        json!({"type": "plan", "id": "i", "text": ""}),
        json!({"type": "reasoning", "id": "i", "summary": []}),
        json!({"type": "commandExecution", "id": "i", "command": "true", "status": "inProgress"}),
        json!({"type": "fileChange", "id": "i", "changes": [], "status": "inProgress"}),
        json!({"type": "mcpToolCall", "id": "i", "server": "s", "tool": "t", "status": "inProgress"}),
        json!({"type": "dynamicToolCall", "id": "i", "tool": "t", "status": "inProgress"}),
    ];
    for kind in kinds {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.started_as("t1");
        l.line(echo("started", "p1", "t1"));
        l.line(item("started", "t1", json!({"type": "userMessage", "id": "u-other", "content": []})));
        l.line(command_rq(77, "t1", None));
        assert_eq!(l.state("p1"), "begun", "{kind}: neither the user's item nor a command approval");
        l.line(item("started", "t1", kind.clone()));
        assert_eq!(l.state("p1"), "effect", "{kind}: at the item's start");
        assert_eq!(l.r.last("p1").unwrap().turn, Some(1));
    }
}

fn tool_requests() -> [Value; 2] {
    [
        rq(8, "item/permissions/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_perm", "cwd": "/work", "permissions": {"file_system": {"read": ["/work"]}}})),
        question_rq(7, "t1", false),
    ]
}

#[test]
fn t12_a_tool_request_reports_model_output_before_the_request_only_with_a_turn() {
    use workriver_sidecar::adapter::{Adapter, Fact, Out};

    for request in tool_requests() {
        for turn in [Some("t1"), None, Some("")] {
            let mut request = request.clone();
            if let Some(id) = turn {
                request["params"]["turnId"] = json!(id);
            } else {
                request["params"].as_object_mut().unwrap().remove("turnId");
            }
            let mut adapter = Codex::new(&launch(None, None), &environment());
            let facts = adapter.read(&serde_json::to_vec(&request).unwrap(), &mut Out::default());
            let asked = match (&facts[..], turn) {
                ([Fact::ModelOutput { turn }, Fact::Request(asked)], Some("t1")) if turn == "t1" => asked,
                ([Fact::Request(asked)], None | Some("")) => asked,
                _ => panic!("{request}: {facts:?}"),
            };
            assert_eq!(asked.turn.as_deref(), turn);
            assert_eq!(asked.id.as_ref(), request.get("id"));
        }
    }

    let mut adapter = Codex::new(&launch(None, None), &environment());
    let secret = question_rq(9, "t1", true);
    let facts = adapter.read(&serde_json::to_vec(&secret).unwrap(), &mut Out::default());
    assert!(matches!(facts.first(), Some(Fact::ModelOutput { turn }) if turn == "t1"), "{facts:?}");
}

#[test]
fn t12_a_tool_request_ends_its_turns_prompt_once_even_without_a_later_item() {
    for request in tool_requests() {
        let mut wrong_turn = rig(launch(None, None));
        wrong_turn.running("t1");
        let mut other = request.clone();
        other["params"]["turnId"] = json!("other");
        wrong_turn.line(other);
        assert_eq!(wrong_turn.state("m1"), "begun");

        for later_item in [false, true] {
            let mut l = rig(launch(None, None));
            l.running("t1");
            l.line(request.clone());
            assert_eq!(l.r.states("m1"), ["begun", "effect"], "{request}");
            l.line(resolved_of(request["id"].as_u64().unwrap()));
            if later_item {
                l.line(spoke("t1"));
            }
            l.line(completed("t1", "completed"));
            assert_eq!(l.r.states("m1"), ["begun", "effect"], "{request}");
        }
    }
}

#[test]
fn t12_command_file_and_denied_cards_supply_no_model_output() {
    use workriver_sidecar::adapter::{Adapter, Fact, Out};

    let file = rq(3, "item/fileChange/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "patch", "reason": "write approved.txt"}));
    for (request, kind) in [(command_rq(2, "t1", None), "command"), (file, "file"), (review("denied", "t1"), "denied")] {
        let mut adapter = Codex::new(&launch(None, None), &environment());
        let facts = adapter.read(&serde_json::to_vec(&request).unwrap(), &mut Out::default());
        assert!(facts.iter().any(|f| matches!(f, Fact::Request(a) if a.kind == kind)), "{facts:?}");
        assert!(!facts.iter().any(|f| matches!(f, Fact::ModelOutput { .. })), "{facts:?}");
    }
}

// ---- "cannot be used now", and the revert (8.2; section 10) ------------------------------

/// The pair (delivery.md section 10's capture, 0.174.0): `codexErrorInfo: "unauthorized"` and
/// the expiry's words, at the `error` notification and at the turn's end. Expected: `unusable`
/// `sign_in` with Codex's words, before the turn's end; the message to do again; the turn's end
/// `why: failed`. Red: the reason not on Codex's list; `unusable` after the turn's end.
#[test]
fn the_expiry_pair_gives_unusable_sign_in_before_the_turn_s_end() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    let rows = l.r.rows();
    let u = rows.iter().position(|r| r.kind == "unusable").expect("an unusable row");
    assert_eq!((rows[u].body["reason"].as_str(), rows[u].body["text"].as_str()), (Some("sign_in"), Some(EXPIRED)));
    let e = rows.iter().position(|r| r.kind == "turn" && r.body["phase"] == "ended").unwrap();
    assert!(u < e);
    assert_eq!(l.r.states("p1"), vec!["begun", "todo"]);
    assert!(matches!(l.r.turn_ends()[..], [ToDaemon::TurnEnded { why: Some(Why::Failed), .. }]));
}

/// `unauthorized` with other words (the measurement's control: an account that is not the one
/// selected) is not on the list: the turn ends as any failed turn, its message `no_output`, and
/// nothing is reverted. The same words with another class are not either. Red: the class read
/// without the words, or the words without the class.
#[test]
fn unauthorized_with_another_sentence_is_an_ordinary_failed_turn() {
    for error in [json!({"message": "Your workspace is not the account selected for this sign-in.", "codexErrorInfo": "unauthorized"}), json!({"message": EXPIRED, "codexErrorInfo": "other"}), json!({"message": EXPIRED})] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        fails(&mut l, "p1", "t1", error.clone());
        assert!(l.rows("unusable").is_empty(), "{error}");
        assert_eq!(l.r.states("p1"), vec!["begun", "not_done:no_output"], "{error}");
        assert!(l.calls("thread/revert").is_empty(), "{error}");
    }
}

/// With the real core: a try at the minute (`sign_in` has no read) that fails the same way is
/// reverted too, and its message is to do again, each time. Red: the second failure kept on
/// the thread; the message ended at the try.
#[test]
fn a_try_that_fails_the_same_way_is_reverted_and_leaves_the_message_to_do() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    l.minute();
    assert_eq!(l.calls("turn/start").len(), 2, "tried at the minute");
    assert_eq!(l.state("p1"), "begun");
    fails(&mut l, "p1", "t2", expired());
    let reverts: Vec<Value> = l.calls("thread/revert").into_iter().map(|c| c["params"]["beforeTurnId"].clone()).collect();
    assert_eq!(reverts, vec![json!("t1"), json!("t2")]);
    assert_eq!(l.r.states("p1"), vec!["begun", "todo", "begun", "todo"]);
    assert_eq!(l.rows("unusable").len(), 1, "the same reason again is no news");
}

/// The model's first output in a try ends the note: the message `effect`, `usable`. The failed
/// turn leaves the agent idle and the try's is said to be working (4.5). Red: the note left
/// standing after the model answered; the turn that works shown as idle.
#[test]
fn the_model_s_first_output_in_a_try_ends_the_note() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    l.minute();
    l.started_as("t2");
    l.line(echo("started", "p1", "t2"));
    assert!(l.rows("usable").is_empty());
    l.line(spoke("t2"));
    assert_eq!(l.state("p1"), "effect");
    assert_eq!(l.rows("usable").len(), 1);
    l.line(completed("t2", "completed"));
    assert_eq!(state_rows(&l), ["idle", "working", "idle", "working", "idle"]);
}

/// Row 1a of delivery.md section 10: a turn that failed "cannot be used now" with no output of
/// the model, still the tip, is reverted (`thread/revert`, `beforeTurnId` that turn) before the
/// try writes the message again, so the model is given one copy. Both reasons. Red: no revert;
/// the retry written before the revert; a revert of another turn.
#[test]
fn a_failed_turn_without_output_is_reverted_and_the_retry_has_one_copy() {
    for error in [expired(), usage_limit()] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        fails(&mut l, "p1", "t1", error.clone());
        assert_eq!(l.calls("thread/revert").pop().unwrap()["params"], json!({"threadId": "th1", "beforeTurnId": "t1"}), "{error}");
        l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
        l.minute();
        if error == usage_limit() {
            l.reply("account/rateLimits/read", json!({"ordinaryUsageAllowed": true}));
        }
        let m = l.methods();
        let revert = m.iter().position(|x| x == "thread/revert").unwrap();
        let retry = m.iter().rposition(|x| x == "turn/start").unwrap();
        assert!(revert < retry, "{error}: {m:?}");
        assert_eq!(l.calls("turn/start").len(), 2, "{error}: one write per try");
    }
}

/// Section 10 (Lines; the retry's turn id chosen here): a revert Codex took removes the turn,
/// so its id names nothing any more, in the adapter or in the core. A try whose turn Codex
/// names with the reverted id runs as that try's turn: a stop is written for it, its first item
/// is the message's `effect`, and its end ends the span. And a turn Codex starts by itself with
/// that id, before any try: the agent works. Red: the reverted id kept as named, in the core
/// (no interrupt written) or in the adapter (the turn of its own not seen).
#[test]
fn a_reverted_turn_s_id_names_nothing_any_more() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    l.minute();
    assert_eq!(l.calls("turn/start").len(), 2, "the try");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(spoke("t1"));
    assert_eq!(l.state("p1"), "effect");
    let span = l.r.last("p1").unwrap().turn.unwrap();
    l.r.give(vec![workriver_sidecar::testing::stop("s1", 1, span)]);
    assert_eq!(l.calls("turn/interrupt").len(), 1, "the try's turn runs: its interrupt is written");
    l.line(completed("t1", "interrupted"));
    assert_eq!(state_rows(&l).last().map(String::as_str), Some("idle"), "its end ends the span");

    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    let spans = |l: &Lines| l.rows("turn").iter().filter(|r| r.body["phase"] == "started").count();
    let before = spans(&l);
    l.line(started("t1"));
    assert_eq!(spans(&l), before + 1, "a turn of its own runs");
}

/// Section 10 (Lines): a turn is reverted only when it consists of the frames an empty failed
/// turn consists of, as 0.174.0 sent them in T7 (the reply, `turn/started`, the `userMessage`
/// item, `error`, `turn/completed`, and frames that name no turn: `thread/status/changed`,
/// `account/rateLimits/updated`, `thread/readState/changed`). Any other frame that names the
/// turn keeps it: a plan update, a diff, a delta, a token usage update, a request of the
/// harness, a notification of no known kind. Red: a turn reverted with one of these in it; the
/// measured empty turn not reverted.
#[test]
fn a_turn_with_any_frame_but_an_empty_turn_s_is_never_reverted() {
    let request = json!({"id": 77, "method": "item/commandExecution/requestApproval", "params": {"threadId": "th1", "turnId": "t1", "itemId": "c"}});
    let frames = [
        nf("turn/plan/updated", json!({"threadId": "th1", "turnId": "t1", "plan": []})),
        nf("turn/diff/updated", json!({"threadId": "th1", "turnId": "t1", "diff": ""})),
        nf("item/agentMessage/delta", json!({"threadId": "th1", "turnId": "t1", "itemId": "m", "delta": "h"})),
        nf("thread/tokenUsage/updated", json!({"threadId": "th1", "turnId": "t1", "tokenUsage": {}})),
        request,
        nf("x/unknown", json!({"threadId": "th1", "turnId": "t1"})),
    ];
    for frame in frames {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.started_as("t1");
        l.line(echo("started", "p1", "t1"));
        l.line(frame.clone());
        l.line(error_of("t1", usage_limit()));
        l.line(failed_with("t1", usage_limit()));
        assert!(l.calls("thread/revert").is_empty(), "{frame}");
        assert_eq!(l.state("p1"), "todo", "{frame}: still to do again");
    }
    // The turn as 0.174.0 sent it.
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(nf("thread/status/changed", json!({"threadId": "th1", "status": {"type": "active", "activeFlags": []}})));
    l.line(started("t1"));
    l.line(echo("started", "p1", "t1"));
    l.line(echo("completed", "p1", "t1"));
    l.line(nf("account/rateLimits/updated", json!({"rateLimits": {"limitId": "codex"}})));
    l.line(nf("thread/status/changed", json!({"threadId": "th1", "status": {"type": "systemError"}})));
    l.line(error_of("t1", usage_limit()));
    l.line(nf("thread/readState/changed", json!({"threadId": "th1", "readState": {"firstUnread": {"turnId": "t1", "type": "turn"}}})));
    l.line(failed_with("t1", usage_limit()));
    assert_eq!(l.calls("thread/revert").len(), 1, "the measured empty turn is reverted");
}

/// A turn in which the model began an item is never reverted, whatever its error: the output
/// stays in the thread. Red: a revert of a turn with output.
#[test]
fn a_turn_with_output_is_never_reverted() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(item("started", "t1", json!({"type": "reasoning", "id": "rs", "summary": []})));
    l.line(error_of("t1", expired()));
    l.line(failed_with("t1", expired()));
    assert_eq!(l.state("p1"), "effect");
    assert_eq!(l.rows("unusable").len(), 1);
    assert!(l.calls("thread/revert").is_empty());
}

/// For the revert a turn spoke at any item but the user's own, started or completed, whether
/// `ModelOutput` counts its kind or not (section 10): a web search, and a kind the adapter does
/// not map (an invented one stands for any). Such a turn that fails "cannot be used now" is not
/// reverted; its message is to do again, and one copy of the prompt stays in the thread. Red:
/// work removed from the thread because its kind is not on `ModelOutput`'s list.
#[test]
fn a_turn_with_any_item_of_the_model_is_never_reverted() {
    for kind in [json!({"type": "webSearch", "id": "ws", "query": "q"}), json!({"type": "collabAgentToolCall", "id": "cx"})] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        l.started_as("t1");
        l.line(echo("started", "p1", "t1"));
        l.line(item("started", "t1", kind.clone()));
        l.line(item("completed", "t1", kind.clone()));
        l.line(error_of("t1", usage_limit()));
        l.line(failed_with("t1", usage_limit()));
        assert!(l.calls("thread/revert").is_empty(), "{kind}");
        assert_eq!(l.r.states("p1"), vec!["begun", "todo"], "{kind}");
    }
}

/// `beforeTurnId` removes that turn and every later one: a failed turn that is no longer the
/// tip (Codex started a turn of its own after it, 5.4) is not reverted. Red: a revert that
/// would remove a later turn.
#[test]
fn a_failed_turn_that_is_not_the_tip_is_not_reverted() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(error_of("t1", expired()));
    l.line(started("t2"));
    l.line(failed_with("t1", expired()));
    assert!(l.calls("thread/revert").is_empty());
}

/// Lines of the harness before the thread's reply (the harness is the trust boundary): an
/// error of the list and a failed end of a turn read before "up" revert nothing, as there is
/// no thread to revert, and the sidecar goes on. Red: a panic on a thread not given yet.
#[test]
fn a_failed_turn_before_up_reverts_nothing() {
    let mut l = rig(launch(None, None));
    l.hello(VERSION);
    l.line(error_of("t1", usage_limit()));
    l.line(failed_with("t1", usage_limit()));
    assert!(l.calls("thread/revert").is_empty());
}

/// The error of the list is its own turn's (section 10; the order chosen here): an error read
/// for the tip `t2`, then the late end of `t1`, which leaves `t2`'s error; `t2`'s failed end
/// then reverts `t2`. Red: another turn's end taking the error, so the tip that failed with no
/// output stays in the thread.
#[test]
fn the_error_of_the_list_is_taken_by_its_own_turn_s_end_alone() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    l.started_as("t1");
    l.line(echo("started", "p1", "t1"));
    l.line(started("t2"));
    l.line(error_of("t2", usage_limit()));
    l.line(completed("t1", "completed"));
    assert!(l.calls("thread/revert").is_empty(), "t1 is no failed turn of the list");
    l.line(failed_with("t2", usage_limit()));
    assert_eq!(l.calls("thread/revert").pop().map(|c| c["params"].clone()), Some(json!({"threadId": "th1", "beforeTurnId": "t2"})));
}

/// While a revert has no reply the adapter writes no `turn/start`: the try's write is held, and
/// written when the reply comes. Red: the retry written into the revert's round trip.
#[test]
fn no_turn_start_is_written_while_a_revert_has_no_reply() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.minute();
    assert_eq!(l.state("p1"), "begun");
    assert_eq!(l.calls("turn/start").len(), 1, "held");
    l.reply("thread/revert", json!({"thread": {"id": "th1"}}));
    let starts = l.calls("turn/start");
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1]["params"]["clientUserMessageId"], "p1");
}

/// Two tips can fail before either reply. Only the successful revert frees its id,
/// and the next prompt waits for both, in either reply order.
#[test]
fn each_revert_answers_for_its_own_tip() {
    for first in [0, 1] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        fails(&mut l, "p1", "t1", expired());
        l.line(started("t2"));
        l.line(error_of("t2", expired()));
        l.line(failed_with("t2", expired()));
        let calls = l.calls("thread/revert");
        assert_eq!(calls.len(), 2);
        let replies = [
            json!({"id": calls[0]["id"], "result": {}}),
            json!({"id": calls[1]["id"], "error": {"message": "refused"}}),
        ];
        l.minute();
        l.line(replies[first].clone());
        let held = l.calls("turn/start").len();
        l.line(replies[1 - first].clone());
        assert_eq!(held, 1);
        assert_eq!(l.calls("turn/start").len(), 2);
        l.started_as("t1");
        l.line(echo("started", "p1", "t1"));
        l.line(spoke("t1"));
        assert_eq!(l.state("p1"), "effect");
        l.line(completed("t1", "completed"));
        l.line(started("t2"));
        assert_eq!(l.last_state(), "idle", "the refused id is still known");
    }
}

/// With the real core: the harness dies while a revert has no reply. The message is to do
/// already, and stays so. A try held at that moment is begun, and ends `unknown` as any begun
/// message of a harness that died (accepted, section 10). Red: the facts held for the revert,
/// so the message ends `unknown` where it is to do.
#[test]
fn a_death_during_a_revert_leaves_the_message_to_do() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.dies();
    assert_eq!(l.state("p1"), "todo");
    assert_eq!(l.r.kept("p1").map(|k| k.0), Some("todo".into()));
    // A try held when it dies.
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.minute();
    l.dies();
    assert_eq!(l.state("p1"), "unknown");
    assert_eq!(l.calls("turn/start").len(), 1, "no byte of the try was written");
}

/// After a restart the adapter reverts nothing of a start before it: what failed is known in
/// that start's memory only. The new start writes the message at once. Red: a revert written by
/// a start for a turn it never saw.
#[test]
fn nothing_of_an_earlier_start_is_reverted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let mut l = rig_on(&path, launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.dies();
    drop(l);
    let mut second = launch(Some("th1"), None);
    second.generation = 2;
    let mut l = rig_on(&path, second);
    l.hello(VERSION);
    l.reply("thread/resume", thread("th1"));
    l.prompt("p1", "hello");
    assert_eq!(l.methods(), ["initialize", "initialized", "thread/resume", "turn/start"]);
}

/// A revert Codex refuses (the measurement's legacy thread: -32600) is in the agent's file as
/// the frame it is, and changes nothing else: the held try is written, no notice, the note as
/// it was. Red: a refused revert taken for a failure of the harness, or leaving the try held.
#[test]
fn a_revert_that_is_refused_is_recorded_and_changes_nothing_else() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("p1", "hello");
    fails(&mut l, "p1", "t1", expired());
    l.minute();
    let notices = l.notices().len();
    let refusal = json!({"id": l.id("thread/revert"), "error": {"code": -32600, "message": "thread/revert only supports paginated threads"}});
    l.line(refusal.clone());
    l.flush();
    let frames: Vec<Value> = l.rows(FRAME).into_iter().filter_map(|r| r.raw.and_then(|b| serde_json::from_slice(&b).ok())).collect();
    assert!(frames.contains(&refusal), "the refusal's frame is kept");
    assert_eq!(l.notices().len(), notices);
    assert_eq!((l.rows("unusable").len(), l.rows("usable").len()), (1, 0));
    assert_eq!(l.calls("turn/start").len(), 2, "the held try is written");
    assert_eq!(l.state("p1"), "begun");
}

// ---- T9 ---------------------------------------------------------------------------------

/// T9 (Lines; M3's item shapes, and Q0's asynchronous message): what the binary does not send.
/// A line that is not JSON and a notification the adapter has no kind for are `other` rows,
/// and nothing fails; an `agentMessage` with `delivery: "async"` and questions is a `message`
/// row that keeps them as they came, and opens no request; any other message has none; a
/// command's item gives no `pid`, whatever `processId` says (M6).
/// Red: an asynchronous question read as anything but its message, or its choices lost; a line
/// not JSON dropped; a `pid` taken from `processId`.
#[test]
fn t9_what_the_binary_does_not_send() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.r.step(Input::Line(b"not json \xff".to_vec()));
    l.line(nf("thread/somethingNew", json!({"x": 1})));
    let questions = json!([{"title": "Which one?", "options": ["a", "b"]}, {"title": "Why?", "options": null}]);
    let q = json!({"type": "agentMessage", "id": "msg_q", "text": "Which one?", "phase": "final_answer", "delivery": "async", "memoryCitation": null, "moderation": null, "questions": questions});
    l.line(item("completed", "t1", q));
    l.line(item("completed", "t1", json!({"type": "agentMessage", "id": "msg_p", "text": "plain", "phase": "final_answer"})));
    l.line(item("completed", "t1", json!({"type": "agentMessage", "id": "msg_n", "text": "now", "phase": "final_answer", "delivery": "sync", "questions": [{"title": "now"}]})));
    let cmd = json!({"type": "commandExecution", "id": "call_1", "command": "echo hi", "cwd": "/work", "commandActions": [], "status": "completed", "aggregatedOutput": "hi\n", "exitCode": 0, "processId": "12345"});
    l.line(item("completed", "t1", cmd));
    l.flush();
    let others = l.rows("other");
    assert_eq!(others.len(), 2, "{others:?}");
    assert_eq!(others[0].body["native"], "not json \u{fffd}");
    assert!(l.rows("request").is_empty());
    let msg = l.rows("message");
    assert_eq!((msg[0].body["item"].as_str(), msg[0].body["text"].as_str()), (Some("msg_q"), Some("Which one?")));
    assert_eq!(msg[0].body["questions"], questions);
    assert_eq!(msg.len(), 3);
    assert!(msg[1..].iter().all(|m| m.body.get("questions").is_none()), "{msg:?}");
    let tool = &l.rows("tool")[0].body;
    assert_eq!((tool["tool"].as_str(), tool["output"].as_str(), tool["exit"].as_i64()), (Some("command"), Some("hi\n"), Some(0)));
    assert!(tool.get("pid").is_none(), "{tool}");
    assert!(!l.r.effects.iter().any(|e| matches!(e, Effect::Exit(_) | Effect::EndHarness { .. })));
}

/// T9 (Lines; the shape of an MCP call's item as Codex's schema has it: no point triggered a
/// failed MCP call). A completed `mcpToolCall` whose `result` is null and whose `error` says why:
/// the error is the tool row's output. Evidence of the adapter's rule, never of Codex. Red: a
/// null `result` taken as the output, so the reason is lost.
#[test]
fn t9_an_mcp_call_that_failed_has_its_error_as_its_output() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let call = json!({"type": "mcpToolCall", "id": "mcp_1", "server": "s", "tool": "t", "status": "failed", "arguments": {}, "result": null, "error": {"message": "tool unavailable"}});
    l.line(item("completed", "t1", call));
    l.flush();
    let tool = &l.rows("tool")[0].body;
    assert_eq!((tool["tool"].as_str(), tool["output"].clone()), (Some("mcp"), json!({"message": "tool unavailable"})), "{tool}");
}

/// T9 (Lines; an MCP result as Codex's schema has it: `content`, `structuredContent`, `_meta`).
/// A picture an MCP call returned is in the frame its row keeps, and not in its `body` a second
/// time (4.1). Only one in the `content` of a result, of a call that ended `completed`: the rest
/// of it, an error, a failed call's result, an input and a dynamic tool's output stay as they
/// came. Evidence of the adapter's rule, never of Codex. Red: the picture's base64 in the body;
/// an object that looks like one changed elsewhere; a failed call that lost its picture.
#[test]
fn t9_a_picture_an_mcp_call_returned_is_in_its_rows_frame_alone() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let (data, sha256) = picture(5000);
    let image = json!({"type": "image", "data": data, "mimeType": "image/jpeg"});
    let text = json!({"type": "text", "text": "a screen"});
    let noted = json!({"type": "image", "data": data, "mimeType": "image/jpeg", "annotations": null});
    let whole = json!({"content": [image], "image": image});
    let result = json!({"content": [text, image, noted], "structuredContent": whole, "_meta": whole});
    let mcp = |id: &str, status: &str, result: Value, error: Value| json!({"type": "mcpToolCall", "id": id, "server": "s", "tool": "t", "status": status, "arguments": whole, "result": result, "error": error});
    let frame = item("completed", "t1", mcp("mcp_1", "completed", result, Value::Null));
    l.line(frame.clone());
    l.line(item("completed", "t1", mcp("mcp_2", "completed", Value::Null, whole.clone())));
    l.line(item("started", "t1", mcp("mcp_3", "inProgress", whole.clone(), Value::Null)));
    l.line(item("completed", "t1", json!({"type": "dynamicToolCall", "id": "dyn_1", "tool": "t", "arguments": whole, "contentItems": [image]})));
    l.line(item("completed", "t1", mcp("mcp_4", "failed", whole.clone(), Value::Null)));
    l.flush();
    let rows = l.rows("tool");
    let short = json!({"type": "image", "mimeType": "image/jpeg", "bytes": 5000, "sha256": sha256});
    assert!(rows[0].body["output"] == json!({"content": [text, short, noted], "structuredContent": whole, "_meta": whole}), "the result: {}", rows[0].body["output"]["content"].to_string().len());
    assert_eq!(rows[0].body["pictures"], json!([1]));
    assert!(rows[0].raw.as_deref() == Some(frame.to_string().as_bytes()));
    assert!(rows[1].body["output"] == whole, "an error");
    assert!(rows[2].body["output"] == whole, "a call that has not ended");
    assert!(rows[3].body["output"] == json!([image]), "a dynamic tool's output");
    assert!(rows[4].body["output"] == whole, "a failed call's result");
    assert!(rows.iter().all(|r| r.body["input"] == whole), "an input");
    assert!(rows[1..].iter().all(|r| r.body.get("pictures").is_none()), "a row that lost none");
}

/// T9 (Lines; M3's delta methods): a `delta` row says of which row kind its item is (4.3: `of`),
/// so a reader joins it to that item's block: a message's and a plan's text, a reasoning's, a
/// command's or a file change's output. It has the piece's text, and no frame that would have it
/// too. Evidence of the adapter's rule, never of Codex. Red: a reasoning's or a command's output
/// taken for a message's text; the text of one method lost.
#[test]
fn t9_a_delta_names_the_kind_of_its_item() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let deltas = [
        ("item/agentMessage/delta", "msg_1", "message"),
        ("item/plan/delta", "plan_1", "message"),
        ("item/reasoning/summaryTextDelta", "rs_1", "reasoning"),
        ("item/reasoning/textDelta", "rs_2", "reasoning"),
        ("item/commandExecution/outputDelta", "call_1", "output"),
        ("item/fileChange/outputDelta", "call_2", "output"),
    ];
    for (method, id, _) in deltas {
        l.line(nf(method, json!({"threadId": "th1", "turnId": "t1", "itemId": id, "delta": format!("text of {method}")})));
    }
    l.flush();
    let got: Vec<(Value, Option<Vec<u8>>)> = l.rows("delta").into_iter().map(|r| (r.body, r.raw)).collect();
    assert_eq!(got, deltas.map(|(method, id, of)| (json!({"item": id, "of": of, "text": format!("text of {method}")}), None)));
    // Each `of` is of the page's type, whose reader fails at once on any other.
    let page = workriver_sidecar::testing::page_delta_of();
    assert!(deltas.iter().all(|(_, _, of)| page.iter().any(|p| p == of)), "the page's DeltaOf: {page:?}");
}

/// T9 (Lines; frames the binary was not made to send). A delta loses its frame only for a piece
/// that is kept (4.1): one that does not name its thread, its turn and its item, or whose text is
/// missing or no string, is the frame, whole. An empty name is none. Evidence of the adapter's
/// rule, never of Codex. Red: a `delta` row of no item or with a null text, and the frame gone.
#[test]
fn t9_a_delta_with_no_piece_is_kept_whole() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let strange = [
        json!({"threadId": "th1", "turnId": "t1", "delta": "of no item"}),
        json!({"threadId": "th1", "turnId": "t1", "itemId": 7, "delta": "of no name"}),
        json!({"threadId": "th1", "turnId": "t1", "itemId": "msg_1"}),
        json!({"threadId": "th1", "turnId": "t1", "itemId": "msg_1", "delta": {"text": "no string"}}),
        json!({"threadId": "th1", "turnId": "t1", "itemId": "", "delta": "of an empty name"}),
        json!({"threadId": "th1", "itemId": "msg_1", "delta": "of no turn"}),
        json!({"threadId": "th1", "turnId": null, "itemId": "msg_1", "delta": "of no turn"}),
        json!({"threadId": "th1", "turnId": "", "itemId": "msg_1", "delta": "of no turn"}),
        json!({"turnId": "t1", "itemId": "msg_1", "delta": "of no thread"}),
        json!({"threadId": "", "turnId": "t1", "itemId": "msg_1", "delta": "of no thread"}),
    ]
    .map(|params| nf("item/agentMessage/delta", params));
    for frame in &strange {
        l.line(frame.clone());
    }
    l.flush();
    let others = l.rows("other");
    assert_eq!(others.iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), strange);
    assert_eq!(others.iter().map(|r| r.raw.clone().unwrap()).collect::<Vec<_>>(), strange.iter().map(|f| f.to_string().into_bytes()).collect::<Vec<_>>());
    assert!(l.rows("delta").is_empty());
}

/// T9 (Lines; no point made Codex give one item's name twice). Pieces are joined within one
/// thread and one turn of Codex (4.1): the same name in another thread or another turn is another
/// item, though all came in one batch and no row of workriver's stands between them. What tells
/// them apart is not in the rows. Evidence of the adapter's rule, never of Codex. Red: the text of
/// two items in one row.
#[test]
fn t9_pieces_join_only_within_one_thread_and_turn_of_codex() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let piece = |thread: &str, turn: &str, text: &str| nf("item/agentMessage/delta", json!({"threadId": thread, "turnId": turn, "itemId": "a", "delta": text}));
    let turn = |what: &str, id: &str, status: &str| nf(&format!("turn/{what}"), json!({"threadId": "th2", "turn": {"id": id, "items": [], "status": status}}));
    for line in [
        piece("th1", "t1", "A"),
        piece("th1", "t1", "B"),
        turn("started", "t2", "inProgress"),
        piece("th2", "t2", "C"),
        turn("completed", "t2", "interrupted"),
        turn("started", "t3", "inProgress"),
        piece("th2", "t3", "D"),
        piece("th2", "t3", "E"),
        piece("th3", "t3", "F"),
        piece("th1", "t1", "G"),
    ] {
        l.line(line);
    }
    assert!(l.rows("delta").is_empty(), "one batch");
    l.flush();
    let of = |text: &str| json!({"item": "a", "of": "message", "text": text});
    assert_eq!(l.rows("delta").into_iter().map(|r| r.body).collect::<Vec<_>>(), ["AB", "C", "DE", "F", "G"].map(of));
}

/// T9 (Lines; the same turns with pieces that do not say of which turn they are, as the binary was
/// not made to send). Two that name none are not of one turn for that: each is its frame, whole,
/// where it came (4.1). Evidence of the adapter's rule, never of Codex. Red: the pieces of two
/// turns in one row, with no frame left that parts them.
#[test]
fn t9_pieces_that_name_no_turn_are_not_of_one_turn() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let turn = |what: &str, id: &str, status: &str| nf(&format!("turn/{what}"), json!({"threadId": "th2", "turn": {"id": id, "items": [], "status": status}}));
    let piece = |text: &str| nf("item/agentMessage/delta", json!({"threadId": "th2", "itemId": "a", "delta": text}));
    let lines = [turn("started", "t2", "inProgress"), piece("two"), turn("completed", "t2", "interrupted"), turn("started", "t3", "inProgress"), piece("three"), turn("completed", "t3", "interrupted")];
    for line in &lines {
        l.line(line.clone());
    }
    l.flush();
    assert!(l.rows("delta").is_empty());
    let kept: Vec<(String, Value)> = l.r.rows().into_iter().filter(|r| r.kind == FRAME || r.kind == "other").map(|r| (r.kind, serde_json::from_slice(&r.raw.unwrap()).unwrap())).collect();
    let want = lines.map(|v| (if v["method"] == "item/agentMessage/delta" { "other" } else { FRAME }.to_owned(), v));
    assert!(kept.ends_with(&want), "{kept:#?}");
}

/// T9 (Lines; a file change's item as Codex's schema has it: each change its `path`, `kind` and
/// `diff`, the update's diff its hunks, an added or deleted file's its content). The tool row's
/// `diff` is one unified text (4.3), each file under its own header, so a reader parses every
/// file and names it. Evidence of the adapter's rule, never of Codex. Red: the list of changes
/// as it came, which no diff reader takes.
#[test]
fn t9_a_file_change_s_diff_is_one_unified_text() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let changes = json!([
        {"path": "src/a.rs", "kind": {"type": "update", "move_path": null}, "diff": "@@ -1 +1 @@\n-old\n+new\n"},
        {"path": "src/b.rs", "kind": {"type": "update", "move_path": "src/c.rs"}, "diff": "@@ -2 +2 @@\n-x\n+y"},
        {"path": "src/d.rs", "kind": {"type": "add"}, "diff": "one\ntwo\n"},
        {"path": "src/e.rs", "kind": {"type": "delete"}, "diff": "gone\n"},
    ]);
    l.line(item("completed", "t1", json!({"type": "fileChange", "id": "call_f", "status": "completed", "changes": changes})));
    l.flush();
    let tool = &l.rows("tool")[0].body;
    let want = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n\
                --- a/src/b.rs\n+++ b/src/c.rs\n@@ -2 +2 @@\n-x\n+y\n\
                --- /dev/null\n+++ b/src/d.rs\n@@ -0,0 +1,2 @@\n+one\n+two\n\
                --- a/src/e.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-gone\n";
    assert_eq!((tool["tool"].as_str(), tool["title"].as_str(), tool["diff"].as_str()), (Some("file"), Some("src/a.rs, src/b.rs, src/d.rs, src/e.rs"), Some(want)), "{tool}");
}

/// T9 (Lines; frames the binary was not made to send). An `other` row keeps the whole frame in
/// `native` (4.3): a reply to no call of ours, with its result, and a completed item of a kind
/// the adapter does not map, with its method. Evidence of the adapter's rule, never of Codex.
/// Red: `native` rebuilt from a part of the frame (the reply's id alone, the item's params).
#[test]
fn t9_an_other_row_keeps_the_whole_frame() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let reply = json!({"id": 999, "result": {"x": 1}});
    let unknown = item("completed", "t1", json!({"type": "somethingNew", "id": "n1"}));
    l.line(reply.clone());
    l.line(unknown.clone());
    l.flush();
    let natives: Vec<Value> = l.rows("other").into_iter().map(|r| r.body["native"].clone()).collect();
    assert_eq!(natives, vec![reply, unknown]);
}

/// T9 (Lines). `turn/moderationMetadata`, which says nothing to a reader, is a `frame` row that
/// holds it whole and gives nothing up (4.1, 5.8), by its exact name alone: a method nobody
/// knows is an `other` row, whole. Red: it as an `other` row; a name that only begins like it
/// taken for it.
#[test]
fn t9_moderation_metadata_is_a_frame_row_and_what_is_unknown_is_not() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    let of = |method: &str| nf(method, json!({"threadId": "th1", "turnId": "t1", "metadata": {"presentation": {}}}));
    let (known, unknown) = (of("turn/moderationMetadata"), [of("turn/moderationMetadata/v2"), of("turn/unheardOf")]);
    l.flush();
    let before = l.rows(FRAME).len();
    l.line(known.clone());
    for frame in &unknown {
        l.line(frame.clone());
    }
    l.flush();
    let held: Vec<Value> = l.rows(FRAME)[before..].iter().map(|r| serde_json::from_slice(r.raw.as_ref().unwrap()).unwrap()).collect();
    assert_eq!(held, [known]);
    assert_eq!(l.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), unknown);
}

/// An error reply to `turn/start` (8.2: "or the reply to the write itself"): one of the list is
/// `unusable` and leaves the message to do; any other is the write's refusal, `refused`. The
/// shape of such a reply is not measured: the list is read from the error as the `error`
/// notification carries it. Evidence of the adapter's rule, never of Codex. Red: every error
/// reply taken for a refusal.
#[test]
fn an_error_reply_of_the_list_leaves_the_message_to_do() {
    for (error, after) in [(json!({"code": -32603, "message": "scripted quota", "codexErrorInfo": "usageLimitExceeded"}), "todo"), (json!({"code": -32600, "message": "bad input"}), "not_done:refused")] {
        let mut l = rig(launch(None, None));
        l.up(VERSION);
        l.prompt("p1", "hello");
        let id = l.id("turn/start");
        l.line(json!({"id": id, "error": error}));
        assert_eq!(l.state("p1"), after, "{error}");
        assert_eq!(l.rows("unusable").len(), usize::from(after == "todo"), "{error}");
    }
}

// ---- requests (5.5; 14.1.3, commit 6) ----------------------------------------------------

/// A request of Codex's, `id` its own: M13's, M14's, M15's and Q1's shapes.
fn rq(id: u64, method: &str, params: Value) -> Value {
    json!({"id": id, "method": method, "params": params})
}

/// A command approval of `turn`, as 0.174.0 sent it (M1, M13); `decisions`: its
/// `availableDecisions`, or none.
fn command_rq(id: u64, turn: &str, decisions: Option<Value>) -> Value {
    let mut p = json!({"threadId": "th1", "turnId": turn, "itemId": format!("call_{id}"), "startedAtMs": 1, "command": "/bin/echo m13", "cwd": "/work", "reason": "needs the network"});
    if let Some(d) = decisions {
        p["availableDecisions"] = d;
    }
    rq(id, "item/commandExecution/requestApproval", p)
}

/// The three 0.174.0 offers for an escalated command (M13).
fn offered() -> Value {
    json!(["accept", {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["/bin/echo", "m13"]}}, "cancel"])
}

fn resolved_of(id: u64) -> Value {
    nf("serverRequest/resolved", json!({"threadId": "th1", "requestId": id}))
}

/// The shade question of Q1 (`isSecret` as given).
fn question_rq(id: u64, turn: &str, secret: bool) -> Value {
    rq(id, "item/tool/requestUserInput", json!({"threadId": "th1", "turnId": turn, "itemId": "call_q", "isBlocking": false, "autoResolutionMs": null,
        "questions": [{"id": "shade", "header": "Shade", "question": "Which shade?", "isOther": true, "isSecret": secret, "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}]}))
}

impl Lines {
    /// Up on `th1`, a message begun and running in `turn`.
    fn running(&mut self, turn: &str) {
        self.up(VERSION);
        self.prompt("m1", "go");
        self.started_as(turn);
        self.line(started(turn));
        self.line(echo("started", "m1", turn));
    }

    /// The `request` rows, in order.
    fn requests(&self) -> Vec<Value> {
        self.rows("request").into_iter().map(|r| r.body).collect()
    }

    /// The `settled` rows, as `(request, how)`.
    fn settled(&self) -> Vec<(u64, String)> {
        self.rows("settled").into_iter().map(|r| (r.body["request"].as_u64().unwrap(), r.body["how"].as_str().unwrap().to_owned())).collect()
    }

    /// workriver's id of the `n`-th request row (from 0).
    fn seq(&self, n: usize) -> u64 {
        self.requests()[n]["request"].as_u64().unwrap()
    }

    fn answer(&mut self, entry: &str, request: u64, option: &str) -> Vec<Effect> {
        self.r.give(vec![workriver_sidecar::testing::answer(entry, 1, request, option)])
    }

    fn answer_form(&mut self, entry: &str, request: u64, answer: Value) -> Vec<Effect> {
        self.r.give(vec![workriver_sidecar::testing::given(entry, "answer", json!({"answer": {"generation": 1, "request": request, "answer": answer}}), 300, 0)])
    }

    /// The replies written to Codex's requests (no method), in order.
    fn replies(&self) -> Vec<Value> {
        self.r.written.iter().map(|(v, _)| v.clone()).filter(|v| v.get("method").is_none()).collect()
    }

    fn last_state(&self) -> String {
        state_rows(self).pop().unwrap_or_default()
    }
}

/// A1 (Lines; M1's and M13's shapes). A command approval: where it runs, as its frame's `cwd`;
/// its options are what it lists, by workriver's ids, each payload as it came; the answer written is `{decision: <payload>}`
/// addressed by Codex's id, and the core settles it at its write (no reply to come). Red: a
/// payload rebuilt from the id; a `decline` offered that the request did not list; the answer
/// settled at its mark, or left to Codex's `resolved`; no `cwd`.
#[test]
fn a1_a_command_approval_offers_what_it_lists_and_is_settled_at_its_write() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(7, "t1", Some(offered())));
    let req = &l.requests()[0];
    assert_eq!((req["kind"].as_str(), req["item"].as_str(), req["summary"].as_str(), req["why"].as_str()), (Some("command"), Some("call_7"), Some("/bin/echo m13"), Some("needs the network")));
    assert_eq!(req["cwd"], "/work");
    let ids: Vec<&str> = req["options"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["accept", "amend_exec_policy", "cancel"]);
    assert_eq!(req["options"][1]["payload"], offered()[1]);
    assert_eq!(req["native"], command_rq(7, "t1", Some(offered())));
    assert_eq!(l.last_state(), "blocked");
    let seq = l.seq(0);
    l.answer("a1", seq, "amend_exec_policy");
    assert_eq!(l.replies(), [json!({"id": 7, "result": {"decision": offered()[1]}})]);
    assert_eq!(l.state("a1"), "begun", "begun at the mark, no result before the write is done");
    assert!(l.settled().is_empty());
    l.r.wrote("a1");
    assert_eq!(l.state("a1"), "effect");
    assert_eq!(l.settled(), [(seq, "answered".to_owned())]);
    assert_eq!(l.last_state(), "working");
    // Codex's own word after it finds the request settled: nothing moves.
    l.line(resolved_of(7));
    assert_eq!(l.settled().len(), 1);
    assert_eq!(l.r.states("a1").iter().filter(|s| *s == "effect").count(), 1);
}

/// A1 (Lines; no point made Codex offer one). A decision that holds a picture is an option whose
/// payload is that decision as it came, and is written back so (4.1: a request stays whole).
/// Evidence of the adapter's rule, never of Codex. Red: a picture taken out of what the answer
/// sends, while `native` still has it.
#[test]
fn a1_a_picture_in_an_option_stays() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    let image = json!({"type": "image", "data": picture(5000).0, "mimeType": "image/png"});
    let decision = json!({"acceptThis": {"content": [image], "output": {"content": [image]}}});
    let ask = command_rq(7, "t1", Some(json!([decision, "cancel"])));
    l.line(ask.clone());
    let request = l.requests().pop().unwrap();
    assert!(request["options"][0]["payload"] == decision, "the option's payload");
    assert!(request["native"] == ask, "the request as it came");
    let seq = l.seq(0);
    l.answer("a1", seq, "other:1");
    assert!(l.replies() == [json!({"id": 7, "result": {"decision": decision}})], "the answer");
}

/// A1 (Lines; for what 0.174.0 does not give): with no `availableDecisions` a command offers a
/// file's four; a decision workriver has no id for is `other:1`, labelled with Codex's name of
/// it, its payload as it came.
#[test]
fn a1_an_absent_list_is_a_file_s_four_and_an_unknown_decision_is_other() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(1, "t1", None));
    let new = json!({"somethingNew": {"x": 1}});
    l.line(command_rq(2, "t1", Some(json!(["accept", new.clone(), "decline", "later"]))));
    let ids = |r: &Value| r["options"].as_array().unwrap().iter().map(|o| (o["id"].as_str().unwrap().to_owned(), o["label"].as_str().map(str::to_owned))).collect::<Vec<_>>();
    let reqs = l.requests();
    assert_eq!(ids(&reqs[0]), [("accept".into(), None), ("accept_session".into(), None), ("decline".into(), None), ("cancel".into(), None)]);
    assert_eq!(ids(&reqs[1]), [("accept".into(), None), ("other:1".into(), Some("somethingNew".into())), ("decline".into(), None), ("other:2".into(), Some("later".into()))]);
    l.answer("a", l.seq(1), "other:1");
    assert_eq!(l.replies(), [json!({"id": 2, "result": {"decision": new}})]);
}

/// A network amendment of the 0.174.0 schema (`applyNetworkPolicyAmendment`, its
/// `NetworkPolicyAmendment {host, action}`), for `action` on `host`.
fn network(action: &str, host: &str) -> Value {
    json!({"applyNetworkPolicyAmendment": {"network_policy_amendment": {"host": host, "action": action}}})
}

/// The ids of request row `r`'s options.
fn option_ids(r: &Value) -> Vec<String> {
    r["options"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap().to_owned()).collect()
}

/// A1 (Lines; the 0.174.0 schema: "a persistent network policy rule (allow/deny) for this
/// host"). A network amendment's id says its action, from the frame: `amend_network_allow`,
/// `amend_network_deny`; the option chosen is the payload written, to the bytes. 0.174.0's own
/// list offers at most the allow (codex-rs/protocol/src/approvals.rs at rust-v0.174.0,
/// `default_available_decisions`), and no case triggered it (M16); the deny alone and the two
/// together are scripted from the schema, which 0.174.0 does not send. Red: one id for both
/// actions, so that choosing the deny writes the allow.
#[test]
fn a1_a_network_amendment_s_id_says_its_action() {
    let (allow, deny) = (network("allow", "example.com"), network("deny", "example.com"));
    for (list, want) in [(json!(["accept", allow.clone(), "cancel"]), vec!["accept", "amend_network_allow", "cancel"]), (json!(["accept", deny.clone(), "cancel"]), vec!["accept", "amend_network_deny", "cancel"])] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        l.line(command_rq(7, "t1", Some(list.clone())));
        assert_eq!(option_ids(&l.requests()[0]), want);
        l.answer("a", l.seq(0), want[1]);
        assert_eq!(l.replies(), [json!({"id": 7, "result": {"decision": list[1]}})]);
    }
    // Both in one list: each option chosen writes its own payload.
    for (option, payload) in [("amend_network_allow", &allow), ("amend_network_deny", &deny)] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        l.line(command_rq(7, "t1", Some(json!(["accept", allow.clone(), deny.clone(), "cancel"]))));
        assert_eq!(option_ids(&l.requests()[0]), ["accept", "amend_network_allow", "amend_network_deny", "cancel"]);
        l.answer("a", l.seq(0), option);
        let written: Vec<Value> = l.r.written.iter().map(|(v, _)| v.clone()).filter(|v| v.get("method").is_none()).collect();
        assert_eq!(written, [json!({"id": 7, "result": {"decision": payload}})], "{option}");
        assert_eq!(written[0]["result"]["decision"]["applyNetworkPolicyAmendment"]["network_policy_amendment"]["action"], option.trim_start_matches("amend_network_"));
    }
}

/// A command approval with an unreadable list, refused as R1 at the adapter (5.5): an error
/// reply in the step of its line, the frame whole in an `other` row, a notice; no request,
/// the agent not `blocked`.
fn refused_at_once(l: &mut Lines, frame: Value) {
    let effects = l.line(frame.clone());
    let wrote: Vec<Value> = effects.iter().filter_map(|e| match e {
        Effect::Write { bytes, .. } => Some(serde_json::from_slice::<Value>(bytes).unwrap()),
        _ => None,
    }).collect();
    assert_eq!(wrote.len(), 1, "{frame}");
    assert_eq!(wrote[0]["id"], frame["id"], "{frame}");
    assert!(wrote[0]["error"]["message"].is_string(), "{frame}: an error");
    assert!(l.requests().is_empty(), "{frame}: no card");
    assert!(l.rows("other").iter().any(|r| r.body["native"] == frame), "{frame}: the frame whole");
    assert!(l.notices().iter().any(|b| b["show"] == true), "{frame}: a notice the user sees");
    assert_eq!(l.last_state(), "working", "{frame}");
}

/// A1 (Lines; scripted from the schema, whose list has no rule against it): a list in which
/// two options have one id is malformed: refused, no card. Two of one string, two network
/// amendments of one action for two hosts, and an amendment whose action is neither of the
/// schema's two. Red: a card whose second option of an id answers with the first's payload.
#[test]
fn a1_two_options_of_one_id_are_refused() {
    for list in [json!(["accept", "accept", "cancel"]), json!(["accept", network("allow", "a.example"), network("allow", "b.example")]), json!(["accept", network("maybe", "example.com")]), json!(["accept", {"applyNetworkPolicyAmendment": {}}])] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        refused_at_once(&mut l, command_rq(7, "t1", Some(list)));
    }
}

/// A1 (Lines; the 0.174.0 schema: `availableDecisions` is `["array", "null"]`, "Ordered list of
/// decisions the client may present for this prompt"). Null is as absent: a file's four. A
/// list that is there and is not a list is malformed: refused, no card. Red: a string or an
/// object taken as no list, so that the card offers four options Codex never listed.
#[test]
fn a1_a_list_that_is_not_a_list_is_refused() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(1, "t1", Some(Value::Null)));
    assert_eq!(option_ids(&l.requests()[0]), ["accept", "accept_session", "decline", "cancel"]);
    for list in [json!("accept"), json!({"accept": true}), json!(3)] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        refused_at_once(&mut l, command_rq(7, "t1", Some(list)));
    }
}

/// A2 (Lines; M14's and M15's shapes). A file approval offers its four and names no directory,
/// as its frame names none; a permissions approval its frame's `cwd`, and offers `grant_turn`,
/// `grant_session`, `deny`, whose answers are `{permissions, scope}` as 5.5 has them. Red: a
/// deny that grants what was asked; a scope lost; a directory guessed or lost.
#[test]
fn a2_a_file_and_a_permissions_approval() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(rq(3, "item/fileChange/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_file", "startedAtMs": 1, "reason": "write approved.txt"})));
    let asked = json!({"file_system": {"read": ["/work"]}});
    l.line(rq(4, "item/permissions/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_perm", "startedAtMs": 1, "cwd": "/work", "permissions": asked, "reason": "Read the directory"})));
    let reqs = l.requests();
    assert_eq!((reqs[0]["kind"].as_str(), reqs[0]["item"].as_str()), (Some("file"), Some("call_file")));
    assert_eq!((&reqs[0]["cwd"], &reqs[1]["cwd"]), (&Value::Null, &json!("/work")));
    let ids = |r: &Value| r["options"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(ids(&reqs[0]), ["accept", "accept_session", "decline", "cancel"]);
    assert_eq!(ids(&reqs[1]), ["grant_turn", "grant_session", "deny"]);
    let (file, perm) = (l.seq(0), l.seq(1));
    l.answer("af", file, "decline");
    l.answer("ap", perm, "deny");
    assert_eq!(l.replies(), [json!({"id": 3, "result": {"decision": "decline"}}), json!({"id": 4, "result": {"permissions": {}, "scope": "turn"}})]);
    for (o, scope) in [("grant_turn", "turn"), ("grant_session", "session")] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        l.line(rq(4, "item/permissions/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_perm", "startedAtMs": 1, "cwd": "/work", "permissions": asked})));
        l.answer("ap", l.seq(0), o);
        assert_eq!(l.replies(), [json!({"id": 4, "result": {"permissions": asked, "scope": scope}})]);
    }
}

/// The rows of `kind`s of a rig: tool rows and requests, a request without its own id (its
/// event's `seq`, which differs by what came before it).
fn asked_rows(rows: Vec<Row>) -> Vec<(String, Value)> {
    rows.into_iter()
        .filter(|r| r.kind == "tool" || r.kind == "request")
        .map(|mut r| {
            let body = r.body.as_object_mut().unwrap();
            body.remove("request");
            // A limit's end is the request's own time and the limit: each rig's clock; it is
            // there or not, which the comparison keeps.
            if let Some(e) = body.get_mut("expires") {
                assert!(e.is_string(), "{e}");
                *e = json!("a time");
            }
            (r.kind, r.body)
        })
        .collect()
}

/// The fake harness's `ask_command`, `ask_file`, `ask_permissions`, `ask_question` and
/// `ask_denied` (`testing::asks`, which the page's tests raise) write the rows this adapter
/// writes of the frames of M13, A2, Q5, T9 and D1: the file's item started with its change, then its request. Red:
/// a field the fake's rows lack, add, or word otherwise.
#[test]
fn the_fake_harness_asks_as_this_adapter_writes() {
    let asked = json!({"file_system": {"read": ["/work"]}});
    let frames = [
        ("command", 5, vec![command_rq(5, "t1", Some(offered()))]),
        ("file", 3, vec![
            item("started", "t1", json!({"type": "fileChange", "id": "call_file", "status": "inProgress", "changes": [{"path": "approved.txt", "kind": {"type": "add"}, "diff": "approved\n"}]})),
            rq(3, "item/fileChange/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_file", "startedAtMs": 1, "reason": "write approved.txt"})),
        ]),
        ("permissions", 4, vec![rq(4, "item/permissions/requestApproval", json!({"threadId": "th1", "turnId": "t1", "itemId": "call_perm", "startedAtMs": 1, "cwd": "/work", "permissions": asked, "reason": "Read the directory"}))]),
        ("question", 11, vec![question_rq(11, "t1", false)]),
        ("denied", 12, vec![review("denied", "t1")]),
    ];
    for (kind, req, frames) in frames {
        let mut l = rig(launch(None, None));
        l.running("t1");
        for f in frames {
            l.line(f);
        }
        l.flush();
        let mut fake = Rig::new(1);
        fake.up();
        for line in workriver_sidecar::testing::asks(kind, req, "t1") {
            fake.harness(line);
        }
        fake.step(Input::Timer(Timer::Flush));
        let ours = asked_rows(l.r.rows());
        assert!(!ours.is_empty(), "{kind}");
        assert_eq!(asked_rows(fake.rows()), ours, "{kind}");
    }
}

/// A10 (Lines; K5's histories on the Codex adapter). One Codex id, two requests of one start:
/// the first answered and resolved, a second of the same id answered, then its `resolved`; two
/// of one id, neither resolved, then a `resolved` of it; two of one id, neither answered, and
/// an answer for the second. Red: a request found by Codex's id; a reply written when two
/// calls of its id await one.
#[test]
fn a10_one_codex_id_two_requests() {
    // The first answered and resolved; a second with the same id: its `resolved` names it.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(5, "t1", Some(offered())));
    l.answer("a", l.seq(0), "accept");
    l.r.wrote("a");
    l.line(resolved_of(5));
    l.line(command_rq(5, "t1", Some(offered())));
    let b = l.seq(1);
    l.line(resolved_of(5));
    assert_eq!(l.settled(), [(l.seq(0), "answered".to_owned()), (b, "withdrawn".to_owned())]);

    // Two of one id, neither resolved: a `resolved` of that id names nothing.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(5, "t1", Some(offered())));
    l.line(command_rq(5, "t1", Some(offered())));
    l.line(resolved_of(5));
    assert!(l.settled().is_empty(), "a resolved that two are owed names nothing");
    // An answer for the second cannot name one call: nothing written, never begun.
    l.answer("b", l.seq(1), "accept");
    assert!(l.replies().is_empty());
    assert_eq!(l.r.states("b"), ["not_done:cannot_read"]);
    assert_eq!(l.last_state(), "blocked");
}

/// R1 (Lines; M8's shapes, and the schema's for the kinds not provoked). Each of the six
/// refused kinds and a method not in the schema: a reply is written in the step of its line
/// (before the next is read), an `other` row with the frame whole, a notice the user sees; no
/// request, the state not `blocked`. An MCP form is declined in its own words. Red: a refused
/// request opened; no reply written; an error written to an MCP form.
#[test]
fn r1_the_refused_kinds() {
    let kinds = ["mcpServer/elicitation/request", "item/tool/call", "account/chatgptAuthTokens/refresh", "attestation/generate", "applyPatchApproval", "execCommandApproval", "some/futureRequest"];
    for (n, m) in kinds.into_iter().enumerate() {
        let mut l = rig(launch(None, None));
        l.running("t1");
        let frame = rq(40 + n as u64, m, json!({"threadId": "th1", "turnId": "t1"}));
        let effects = l.line(frame.clone());
        let wrote: Vec<Value> = effects.iter().filter_map(|e| match e {
            Effect::Write { bytes, .. } => Some(serde_json::from_slice::<Value>(bytes).unwrap()),
            _ => None,
        }).collect();
        if m == "mcpServer/elicitation/request" {
            assert_eq!(wrote, [json!({"id": 40, "result": {"action": "decline"}})], "{m}");
        } else {
            assert_eq!(wrote.len(), 1, "{m}");
            assert_eq!(wrote[0]["id"], json!(40 + n as u64));
            assert!(wrote[0]["error"]["message"].is_string(), "{m}: an error");
        }
        assert!(l.requests().is_empty(), "{m}: no request");
        assert!(l.rows("other").iter().any(|r| r.body["native"] == frame), "{m}: the frame whole");
        assert!(l.notices().iter().any(|b| b["show"] == true && b["text"].as_str().unwrap().contains(m)), "{m}: a notice the user sees");
        assert_eq!(l.last_state(), "working", "{m}");
        assert!(!l.r.sent.iter().any(|f| matches!(f, ToDaemon::PendingAdded(_))), "{m}");
    }
}

/// R4 (Lines; the 0.174.0 schema's `RequestId`: a string, or an integer of format int64). A
/// request whose id is neither cannot be answered by a reply Codex can address: it is a frame
/// the adapter does not recognize, an `other` row whole; nothing written, no card, the agent
/// not `blocked`. A string and an integer are ids. Red: a card opened, or a reply written,
/// under an object id.
#[test]
fn r4_a_request_whose_id_is_not_a_string_or_an_integer_is_not_a_request() {
    for bad in [json!({"n": 1}), json!([1]), json!(1.5), json!(true), Value::Null, json!(u64::MAX)] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        let mut frame = command_rq(7, "t1", Some(offered()));
        frame["id"] = bad.clone();
        let effects = l.line(frame.clone());
        l.flush();
        assert!(!effects.iter().any(|e| matches!(e, Effect::Write { .. })), "{bad}: nothing written");
        assert!(l.requests().is_empty(), "{bad}: no card");
        assert!(l.rows("other").iter().any(|r| r.body["native"] == frame), "{bad}: the frame whole");
        assert_eq!(l.last_state(), "working", "{bad}");
    }
    for good in [json!("req-7"), json!(-7), json!(i64::MAX)] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        let mut frame = command_rq(7, "t1", Some(offered()));
        frame["id"] = good.clone();
        l.line(frame);
        l.answer("a", l.seq(0), "accept");
        assert_eq!(l.replies(), [json!({"id": good, "result": {"decision": "accept"}})]);
    }
}

/// R3 (Lines; Q1's shape with `isSecret` set, which 0.174.0 never sends). A question marked
/// secret is refused as R1, by an error; nothing of it in a `request` row. Red: a secret
/// question shown.
#[test]
fn r3_a_secret_question_is_refused() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    let effects = l.line(question_rq(9, "t1", true));
    assert!(effects.iter().any(|e| matches!(e, Effect::Write { bytes, .. } if serde_json::from_slice::<Value>(bytes).unwrap()["error"].is_object())));
    assert!(l.requests().is_empty());
    assert_eq!(l.last_state(), "working");
    l.line(completed("t1", "completed"));
    assert_eq!(l.r.states("m1"), ["begun", "effect"]);
}

/// A form without an answer the service could accept gets an error at once.
/// The request id is valid here, even when a question id is not.
#[test]
fn an_unreadable_question_is_refused_and_the_turn_goes_on() {
    let q = json!({"id": "shade", "question": "Which shade?", "isOther": true});
    for questions in [
        json!([{"id": 1, "question": "Which shade?", "isOther": true}]),
        json!([q, q]),
        json!([{"id": "shade", "question": "Which shade?", "options": [{"label": null}]}]),
        json!([{"id": "shade", "question": "Which shade?", "options": []}]),
        json!([{"id": "shade", "question": 1, "isOther": true}]),
        json!([]),
        Value::Null,
    ] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        let mut frame = question_rq(9, "t1", false);
        frame["params"]["questions"] = questions.clone();
        l.line(frame);
        assert!(l.requests().is_empty(), "{questions}");
        assert!(matches!(l.replies().as_slice(), [r] if r["id"] == 9 && r["error"].is_object()));
        assert_eq!(l.last_state(), "working");
        l.line(spoke("t1"));
        l.line(completed("t1", "completed"));
        assert_eq!(l.state("m1"), "effect");
        assert_eq!(l.last_state(), "idle");
    }
}

/// Q5 (Lines; Q1's shape). A question is a request with a `form` (5.5) and no options, `holds`
/// true whatever `isBlocking` says: the agent is `blocked`. Its answer `{<id>: [text]}` is
/// written as `{answers: {<id>: {answers: [...]}}}`. Red: `holds` read from `isBlocking`; the
/// answer written as it came.
#[test]
fn q5_a_question_as_a_form() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(question_rq(11, "t1", false));
    let req = &l.requests()[0];
    assert_eq!(req["kind"], "question");
    assert!(req["options"].is_null());
    assert_eq!(req["form"], json!({"questions": [{"id": "shade", "header": "Shade", "text": "Which shade?", "other": true, "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}]}));
    assert_eq!(req["summary"], "Which shade?");
    assert_eq!(l.last_state(), "blocked");
    l.answer_form("aq", l.seq(0), json!({"shade": ["Blue"]}));
    assert_eq!(l.replies(), [json!({"id": 11, "result": {"answers": {"shade": {"answers": ["Blue"]}}}})]);
    l.r.wrote("aq");
    assert_eq!(l.state("aq"), "effect");
}

/// A question's answer that does not read as one (not an object of lists of texts) is
/// `not_done`, `cannot_read`: nothing is written, the sidecar goes on, and the question stays
/// open for an answer that reads. Red: the sidecar ends on it.
#[test]
fn a_question_s_answer_that_does_not_read_is_cannot_read() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(question_rq(11, "t1", false));
    let seq = l.seq(0);
    for (n, bad) in [json!("Blue"), json!({"shade": "Blue"}), json!({"shade": [1]})].into_iter().enumerate() {
        let id = format!("bad{n}");
        l.answer_form(&id, seq, bad.clone());
        assert_eq!(l.r.states(&id), ["not_done:cannot_read"], "{bad}");
    }
    assert!(l.replies().is_empty(), "{:?}", l.replies());
    l.answer_form("aq", seq, json!({"shade": ["Blue"]}));
    assert_eq!(l.replies(), [json!({"id": 11, "result": {"answers": {"shade": {"answers": ["Blue"]}}}})]);
}

/// Q7 (Lines; the history of rule E, 14.1.3: 0.174.0 did not give it, Q2). A question nobody
/// answers while items of its turn start and complete, the turn completes and no `resolved`
/// comes; then an answer. Step by step: open and `blocked` through the items and the turn's
/// end; at the answer's write `effect` and `settled` `answered`. Red: the question settled, or
/// its agent freed, by an item or a turn's end; an answer refused because the turn went on.
#[test]
fn q7_a_question_through_its_turn_s_end() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(question_rq(12, "t1", false));
    let seq = l.seq(0);
    l.line(item("started", "t1", json!({"type": "commandExecution", "id": "call_more", "command": "echo"})));
    l.line(item("completed", "t1", json!({"type": "commandExecution", "id": "call_more", "command": "echo", "status": "completed"})));
    assert!(l.settled().is_empty());
    assert_eq!(l.last_state(), "blocked");
    l.line(completed("t1", "completed"));
    assert!(l.settled().is_empty(), "a turn's end settles no request");
    assert_eq!(l.last_state(), "blocked");
    l.answer_form("aq", seq, json!({"shade": ["Green"]}));
    assert_eq!(l.replies().len(), 1);
    l.r.wrote("aq");
    assert_eq!(l.state("aq"), "effect");
    assert_eq!(l.settled(), [(seq, "answered".to_owned())]);
    assert_eq!(l.last_state(), "idle");
}

/// The two tables of 5.5 (Lines, the real core). The request's: `withdrawn` at Codex's
/// `resolved` with no answer begun; `gone` at the harness's end. The answer's: `effect` at its
/// write done, or at `resolved` when that comes first; `unknown` when the harness goes between
/// the mark and the write done; `request_ended` for an answer to a request settled. Red: a
/// request's state taken from the answer's result; `withdrawn` over `gone`; an answer begun and
/// never ended at the death.
#[test]
fn the_two_tables_of_5_5() {
    // Resolved, nobody answered: withdrawn; a later answer: request_ended, nothing written.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(1, "t1", Some(offered())));
    let seq = l.seq(0);
    l.line(resolved_of(1));
    assert_eq!(l.settled(), [(seq, "withdrawn".to_owned())]);
    l.answer("late", seq, "accept");
    assert_eq!(l.r.states("late"), ["not_done:request_ended"]);
    assert!(l.replies().is_empty());

    // Marked, Codex's `resolved` before the write is reported done: effect, answered, once.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(1, "t1", Some(offered())));
    let seq = l.seq(0);
    l.answer("a", seq, "accept");
    l.line(resolved_of(1));
    assert_eq!(l.state("a"), "effect");
    l.r.wrote("a");
    assert_eq!(l.settled(), [(seq, "answered".to_owned())]);
    assert_eq!(l.r.states("a").iter().filter(|s| *s == "effect").count(), 1);

    // Marked, then the harness dies before the write is done: unknown, gone; and a request
    // nobody answered: gone.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(command_rq(1, "t1", Some(offered())));
    l.line(command_rq(2, "t1", Some(offered())));
    let (a, b) = (l.seq(0), l.seq(1));
    l.answer("a", a, "accept");
    l.dies();
    assert_eq!(l.state("a"), "unknown");
    let mut s = l.settled();
    s.sort();
    assert_eq!(s, [(a, "gone".to_owned()), (b, "gone".to_owned())]);
}

// ---- auto: a denial as a card (5.5; 14.1.3, commit 7) -----------------------------------

/// `item/autoApprovalReview/completed` of `status` for a command of `turn`, as 0.174.0 sent it
/// (M20's shape).
fn review(status: &str, turn: &str) -> Value {
    nf("item/autoApprovalReview/completed", json!({"threadId": "th1", "turnId": turn, "reviewId": "rev-1", "targetItemId": "call_den", "startedAtMs": 10, "completedAtMs": 20, "decisionSource": "agent",
        "review": {"status": status, "riskLevel": "low", "userAuthorization": "low", "rationale": "Scripted refusal."},
        "action": {"type": "command", "source": "unifiedExec", "command": "/bin/echo m20", "cwd": "/work"}}))
}

/// The call M20 measured accepted: the assessment as the terminal builds it.
fn approve_call() -> Value {
    json!({"threadId": "th1", "event": {"id": "rev-1", "turn_id": "t1", "started_at_ms": 10, "completed_at_ms": 20, "status": "denied", "decision_source": "agent",
        "action": {"type": "command", "source": "unified_exec", "command": "/bin/echo m20", "cwd": "/work"}, "risk_level": "low", "user_authorization": "low", "rationale": "Scripted refusal."}})
}

/// D1 (Lines; M20's shape). A denial is a request that holds nothing: kind `denied`, one option
/// `approve_retry`, a minute's limit, the command and its `cwd`, the rationale, the target item; the agent
/// stays `working`. Red: a second option; `holds` true; no limit.
#[test]
fn d1_a_denial_is_a_card_that_holds_nothing() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    let effects = l.line(review("denied", "t1"));
    let req = &l.requests()[0];
    assert_eq!((req["kind"].as_str(), req["item"].as_str(), req["summary"].as_str(), req["why"].as_str(), req["why_kind"].as_str()), (Some("denied"), Some("call_den"), Some("/bin/echo m20"), Some("Scripted refusal."), Some("auto_review")));
    assert_eq!(req["cwd"], "/work", "the reviewed command's directory");
    let ids: Vec<&str> = req["options"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["approve_retry"]);
    assert!(req["expires"].is_string(), "a limit: {req}");
    assert!(effects.iter().any(|e| matches!(e, Effect::SetTimer(Timer::Request(s), d) if *s == l.seq(0) && *d == Duration::from_secs(60))), "{effects:?}");
    assert_eq!(l.last_state(), "working");
    // `item/autoApprovalReview/started`, and a review approved: nothing.
    l.line(nf("item/autoApprovalReview/started", json!({"threadId": "th1", "turnId": "t1"})));
    l.line(review("approved", "t1"));
    assert_eq!(l.requests().len(), 1);
    assert!(l.rows("other").is_empty());
}

/// D2 (Lines; M20's shapes). The answer is a call of ours, built as the terminal builds it:
/// nothing settled at its write; its reply `{}` is `Resolved`: `effect`, `settled` `answered`.
/// D3: the same answer given again writes no second call (the core's rule; X5 on the binary).
/// Red: the answer settled at its write; the notice's body sent unchanged; a second call.
#[test]
fn d2_d3_the_answer_is_a_call_settled_at_its_reply() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(review("denied", "t1"));
    let seq = l.seq(0);
    l.answer("ok", seq, "approve_retry");
    let calls = l.calls("thread/approveGuardianDeniedAction");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["params"], approve_call());
    l.r.wrote("ok");
    assert_eq!(l.state("ok"), "begun", "a reply is to come");
    assert!(l.settled().is_empty());
    l.answer("ok", seq, "approve_retry");
    assert_eq!(l.calls("thread/approveGuardianDeniedAction").len(), 1, "D3: one call");
    l.reply("thread/approveGuardianDeniedAction", json!({}));
    assert_eq!(l.state("ok"), "effect");
    assert_eq!(l.settled(), [(seq, "answered".to_owned())]);
    l.answer("ok", seq, "approve_retry");
    assert_eq!(l.calls("thread/approveGuardianDeniedAction").len(), 1, "D3: one call after the reply too");
}

/// A denial's notice of `action` (camelCase, the 0.174.0 schema's
/// `GuardianApprovalReviewAction`), with M20's review.
fn review_of_action(action: Value) -> Value {
    let mut r = review("denied", "t1");
    r["params"]["action"] = action;
    r
}

/// D2 (Lines; the shapes of the 0.174.0 schema, and the call the retry probe saw accepted by
/// the binary for each: `thread/approveGuardianDeniedAction` with the action's `type`, keys,
/// `source` and `protocol` in snake_case, as Codex's `GuardianAssessmentAction` is
/// `#[serde(tag = "type", rename_all = "snake_case")]`, codex-rs/protocol/src/approvals.rs at
/// rust-v0.174.0). Red: the `type` or the protocol left in camelCase, which the binary refuses
/// ("unknown variant `applyPatch`").
#[test]
fn d2_the_retry_of_an_action_that_is_not_a_command() {
    let cases = [
        (json!({"type": "applyPatch", "cwd": "/work", "files": ["/work/a.txt"]}), json!({"type": "apply_patch", "cwd": "/work", "files": ["/work/a.txt"]})),
        (json!({"type": "networkAccess", "target": "https://example.com", "host": "example.com", "protocol": "https", "port": 443}), json!({"type": "network_access", "target": "https://example.com", "host": "example.com", "protocol": "https", "port": 443})),
        (json!({"type": "networkAccess", "target": "example.com:1080", "host": "example.com", "protocol": "socks5Tcp", "port": 1080}), json!({"type": "network_access", "target": "example.com:1080", "host": "example.com", "protocol": "socks5_tcp", "port": 1080})),
        (json!({"type": "mcpToolCall", "server": "s", "toolName": "t", "connectorId": null, "connectorName": null, "toolTitle": null}), json!({"type": "mcp_tool_call", "server": "s", "tool_name": "t", "connector_id": null, "connector_name": null, "tool_title": null})),
        (json!({"type": "execve", "source": "shell", "program": "/bin/echo", "argv": ["/bin/echo", "x"], "cwd": "/work"}), json!({"type": "execve", "source": "shell", "program": "/bin/echo", "argv": ["/bin/echo", "x"], "cwd": "/work"})),
    ];
    for (action, built) in cases {
        let mut l = rig(launch(None, None));
        l.running("t1");
        l.line(review_of_action(action.clone()));
        assert_eq!(l.requests()[0]["summary"], action["type"], "{action}");
        l.answer("ok", l.seq(0), "approve_retry");
        let calls = l.calls("thread/approveGuardianDeniedAction");
        assert_eq!(calls.len(), 1, "{action}");
        let mut want = approve_call();
        want["event"]["action"] = built;
        assert_eq!(calls[0]["params"], want, "{action}");
    }
}

/// D4 (Lines; M20's refusal). An error reply to the call is `AnswerRefused`: the answer
/// `refused`, the card `withdrawn`, Codex's words a notice. Red: "in doubt" for an error.
#[test]
fn d4_an_error_reply_is_refused() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(review("denied", "t1"));
    let seq = l.seq(0);
    l.answer("no", seq, "approve_retry");
    l.r.wrote("no");
    l.error("thread/approveGuardianDeniedAction", "unknown variant `unifiedExec`");
    assert_eq!(l.state("no"), "not_done:refused");
    assert_eq!(l.settled(), [(seq, "withdrawn".to_owned())]);
    assert!(l.notices().iter().any(|n| n["text"].as_str().is_some_and(|t| t.contains("unknown variant `unifiedExec`")) && n["show"] == true), "{:?}", l.notices());
}

/// D4 (Lines): a card nobody answers is `withdrawn` at its limit, nothing written.
#[test]
fn d4_a_card_nobody_answers_is_withdrawn_at_its_limit() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(review("denied", "t1"));
    let seq = l.seq(0);
    let before = l.r.written.len();
    l.r.later(Duration::from_secs(60));
    l.r.step(Input::Timer(Timer::Request(seq)));
    assert_eq!(l.settled(), [(seq, "withdrawn".to_owned())]);
    assert_eq!(l.r.written.len(), before);
    l.answer("late", seq, "approve_retry");
    assert!(l.calls("thread/approveGuardianDeniedAction").is_empty());
}

/// D5 (Lines; M21's shape). A review that timed out is a notice the user sees, no request.
/// Red: a card for `timedOut`.
#[test]
fn d5_a_review_that_timed_out_is_a_notice() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(review("timedOut", "t1"));
    assert!(l.requests().is_empty());
    assert!(l.notices().iter().any(|n| n["text"].as_str().is_some_and(|t| t.contains("/bin/echo m20")) && n["show"] == true), "{:?}", l.notices());
}

/// The adapters' table has `codex` (14.1.3, commit 7): it is the Codex adapter, which starts
/// with `initialize`. (`claude` is in `tests/claude.rs`; an unknown name in `tests/core.rs`.)
#[test]
fn the_table_has_codex() {
    let l = launch(None, None);
    let mut a = workriver_sidecar::adapter::make("codex", &l, &environment()).expect("codex is in the table");
    let mut out = workriver_sidecar::adapter::Out::default();
    a.begin(&mut out);
    let first: Value = serde_json::from_slice(&out.writes[0]).unwrap();
    assert_eq!(first["method"], "initialize");
}

// ---- what runs in the background --------------------------------------------------------

/// A command's item, as 0.179.0 sends it.
fn command(id: impl Into<Value>, actions: &[&str]) -> Value {
    let actions: Vec<Value> = actions.iter().map(|c| json!({"type": "unknown", "command": c})).collect();
    json!({"type": "commandExecution", "id": id.into(), "command": "/bin/zsh -c 'the whole line'", "status": "inProgress", "commandActions": actions})
}

/// Up, and turn `t1` started.
fn in_a_turn() -> Lines {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.line(started("t1"));
    l
}

fn shown(l: &mut Lines) -> Option<(String, u32)> {
    l.r.in_background()
}

/// A command still open when its turn ends runs in the background until its item completes,
/// whatever the turn then (measured: an interrupted turn's goes on too). Red: an item dropped
/// with its turn; an end found by its turn.
#[test]
fn a_command_open_past_its_turn_is_shown_until_its_item_completes() {
    for how in ["completed", "interrupted"] {
        let mut l = in_a_turn();
        for (id, text) in [("c1", "sleep 9"), ("c2", "make all"), ("c3", "ls")] {
            l.line(item("started", "t1", command(id, &[text])));
        }
        assert_eq!(shown(&mut l), None, "its turn runs");
        l.line(item("completed", "t1", command("c3", &["ls"])));
        l.line(completed("t1", how));
        assert_eq!(shown(&mut l), Some(("sleep 9".into(), 2)), "{how}");
        l.line(started("t2"));
        l.line(item("completed", "t1", command("c1", &["sleep 9"])));
        l.line(completed("t2", "completed"));
        assert_eq!(shown(&mut l), Some(("make all".into(), 1)));
        let mut declined = command("c2", &["make all"]);
        declined["status"] = json!("declined");
        l.line(item("completed", "t2", declined));
        assert_eq!(shown(&mut l), None, "over, whatever its status");
    }
}

/// The text is the one action's command, else the line that runs. Red: the shell's line shown
/// where Codex says what is in it.
#[test]
fn a_command_s_text_is_its_one_action_s() {
    for (actions, want) in [(vec!["sleep 9"], "sleep 9"), (vec![], "/bin/zsh -c 'the whole line'"), (vec!["cat a", "grep b"], "/bin/zsh -c 'the whole line'")] {
        let mut l = in_a_turn();
        l.line(item("started", "t1", command("c1", &actions)));
        l.line(completed("t1", "completed"));
        assert_eq!(shown(&mut l), Some((want.into(), 1)), "{actions:?}");
    }
}

/// Only our own thread's commands, each once, and only under an id that can be kept: one that
/// is no text, or longer than 128 bytes, is left out, its row written as ever. Measured of
/// 0.179.0: a sub-agent's items come on our connection under its own thread. Red: any of these
/// counted; an id cut and kept.
#[test]
fn a_command_of_another_thread_or_of_an_unusable_id_is_not_shown() {
    let mut l = in_a_turn();
    let long = "c".repeat(129);
    let mut others = vec![item("started", "t1", command("k1", &["a sub-agent's"])), item("started", "t1", command("k2", &["no thread"])), item("started", "t1", command(7, &["a number"])), item("started", "t1", command(long.clone(), &["long"]))];
    others[0]["params"]["threadId"] = json!("th2");
    others[1]["params"].as_object_mut().unwrap().remove("threadId");
    let n = others.len();
    for o in others {
        l.line(o);
    }
    l.line(completed("t1", "completed"));
    assert_eq!(shown(&mut l), None);
    assert_eq!(l.rows("tool").len(), n, "their rows stay");
    // The same id from another thread ends nothing of ours, and a repeated start is one command.
    l.line(started("t2"));
    l.line(item("started", "t2", command("c".repeat(128), &["ours"])));
    l.line(item("started", "t2", command("c".repeat(128), &["ours again"])));
    let mut end = item("completed", "t2", command("c".repeat(128), &["ours"]));
    end["params"]["threadId"] = json!("th2");
    l.line(end);
    l.line(completed("t2", "completed"));
    assert_eq!(shown(&mut l), Some(("ours".into(), 1)));
}

/// What an end that never came could leave is bounded: 256 commands, the oldest dropped first.
/// Red: no bound; the newest dropped.
#[test]
fn at_most_256_open_commands_are_kept() {
    let mut l = in_a_turn();
    for i in 0..258 {
        l.line(item("started", "t1", command(format!("c{i}"), &[&format!("sleep {i}")])));
    }
    l.line(completed("t1", "completed"));
    assert_eq!(shown(&mut l), Some(("sleep 2".into(), 256)));
}

// ---- a sub-agent's frames ---------------------------------------------------------------

/// `frame` as a sub-agent's: of its own thread `th2` (M26: on our connection, each with its own
/// `threadId`).
fn sub(mut frame: Value) -> Value {
    frame["params"]["threadId"] = json!("th2");
    frame
}

fn ended(l: &Lines) -> Vec<Value> {
    l.rows("turn").into_iter().map(|r| r.body).filter(|b| b["phase"] == "ended").collect()
}

/// 5.2 (Lines; M26). A sub-agent that ends first ends nothing of ours: the agent works on, and a
/// message that waits is written at our own turn's end, not into the running turn. Red: its
/// `turn/completed` read as ours.
#[test]
fn a_sub_agent_that_ends_first_leaves_our_turn_running() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(spoke("t1"));
    l.prompt("m2", "next");
    l.line(sub(started("s1")));
    l.line(sub(spoke("s1")));
    l.line(sub(completed("s1", "completed")));
    assert_eq!(l.calls("turn/start").len(), 1, "the message waits for our turn");
    assert_eq!((l.last_state().as_str(), ended(&l).len()), ("working", 0));
    l.line(completed("t1", "completed"));
    assert_eq!((l.calls("turn/start").len(), ended(&l).len()), (2, 1));
}

/// 5.2 (Lines; M26). The agent that ends first is idle at its own end, whatever its sub-agent does
/// then: what it says is still a row, and begins and ends no turn. Red: `working` up to the
/// sub-agent's end; a turn of ours begun by its frames.
#[test]
fn an_agent_that_ends_before_its_sub_agent_is_idle_at_its_own_end() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(spoke("t1"));
    l.line(sub(started("s1")));
    l.line(completed("t1", "completed"));
    assert_eq!((l.last_state().as_str(), ended(&l).len()), ("idle", 1));
    let before = (state_rows(&l), l.rows("turn").len());
    l.line(sub(spoke("s1")));
    l.line(sub(item("completed", "s1", json!({"type": "agentMessage", "id": "msg-s1", "text": "found it"}))));
    l.line(sub(nf("item/agentMessage/delta", json!({"turnId": "s1", "itemId": "msg-s1", "delta": "found"}))));
    l.line(sub(completed("s1", "completed")));
    l.line(sub(started("s2")));
    l.flush();
    assert_eq!((state_rows(&l), l.rows("turn").len()), before);
    assert_eq!((l.rows("message").len(), l.rows("delta").len(), l.rows("other").len()), (1, 1, 0), "its words stay in the output");
    l.prompt("m2", "next");
    assert_eq!(l.calls("turn/start").len(), 2, "free");
}

/// 5.2 (Lines; M26). A stop names our own turn while a sub-agent's runs, and when it has ended.
/// Red: an interrupt of our thread that names the sub-agent's turn; a stop that finds no turn.
#[test]
fn a_stop_beside_a_sub_agent_s_turn_names_our_own() {
    for over in [false, true] {
        let mut l = rig(launch(None, None));
        l.running("t1");
        l.line(spoke("t1"));
        l.line(sub(started("s1")));
        if over {
            l.line(sub(completed("s1", "completed")));
        }
        l.r.give(vec![workriver_sidecar::testing::stop("st", 1, 1)]);
        let stops: Vec<Value> = l.calls("turn/interrupt").into_iter().map(|c| c["params"].clone()).collect();
        assert_eq!(stops, [json!({"threadId": "th1", "turnId": "t1"})], "the sub-agent's over: {over}");
        l.line(completed("t1", "interrupted"));
        assert_eq!((ended(&l)[0]["how"].as_str(), l.last_state().as_str()), (Some("interrupted"), "idle"), "the sub-agent's over: {over}");
    }
}

/// 5.2, 8.2 (Lines; the shapes of M12 and of Codex's schema). What a sub-agent's turn used, changed
/// and compacted, and how it failed, is not said of ours. Red: its usage or diff in our `turn`
/// row; `why: failed`, a notice, "cannot be used now" or a compaction of ours from it.
#[test]
fn a_sub_agent_s_usage_diff_failure_and_compaction_are_not_ours() {
    let usage = |turn: &str, n: u32| nf("thread/tokenUsage/updated", json!({"threadId": "th1", "turnId": turn, "tokenUsage": {"total": {"totalTokens": n}}}));
    let diff = |turn: &str, d: &str| nf("turn/diff/updated", json!({"threadId": "th1", "turnId": turn, "diff": d}));
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(usage("t1", 1));
    l.line(diff("t1", "ours"));
    l.line(completed("t1", "completed"));
    l.line(started("t2"));
    l.line(usage("t2", 2));
    l.line(diff("t2", "ours too"));
    for f in [started("s1"), usage("s1", 99), diff("s1", "theirs"), compaction("started", "s1", "c1"), compaction("completed", "s1", "c1"), compacted("s1"), compacted("s1"), error_of("s1", usage_limit())] {
        l.line(sub(f));
    }
    l.line(completed("t2", "completed"));
    l.line(sub(failed_with("s1", usage_limit())));
    l.flush();
    let end = ended(&l).pop().unwrap();
    assert_eq!((&end["usage"]["total"]["totalTokens"], end["diff"].as_str(), end["how"].as_str(), end.get("why")), (&json!(2), Some("ours too"), Some("finished"), None));
    assert_eq!(ended(&l).len(), 2);
    assert!(l.notices().is_empty(), "{:?}", l.notices());
    assert_eq!((l.rows("unusable").len(), l.rows("compacted").len(), l.rows("other").len()), (0, 0, 0), "(unusable, compacted, other)");
    assert!(l.calls("thread/revert").is_empty());
    assert_eq!(l.last_state(), "idle");
}

/// Section 10 (Lines; M12's shapes). A sub-agent's turn is not on our thread: our own failed turn is
/// still its tip, and is reverted. Red: the last turn named on the connection taken for the tip.
#[test]
fn a_sub_agent_s_turn_is_not_the_tip_of_our_thread() {
    let mut l = rig(launch(None, None));
    l.up(VERSION);
    l.prompt("m1", "go");
    l.started_as("t1");
    l.line(echo("started", "m1", "t1"));
    l.line(sub(started("s1")));
    l.line(error_of("t1", usage_limit()));
    l.line(failed_with("t1", usage_limit()));
    assert_eq!(l.calls("thread/revert").pop().map(|c| c["params"].clone()), Some(json!({"threadId": "th1", "beforeTurnId": "t1"})));
}

/// 5.2, 5.5 (Lines; M26). A sub-agent waits for its approvals and its questions as ours does: each
/// is a card, blocks and takes its answer, and Codex's word on it is read. It names no turn: with
/// our own over, the agent is idle once it is settled. Red: a request of another thread refused
/// or left out; the sub-agent's turn taken as running from its request, and never ended.
#[test]
fn a_sub_agent_s_request_is_answered_and_runs_no_turn() {
    let file = rq(3, "item/fileChange/requestApproval", json!({"threadId": "th1", "turnId": "s1", "itemId": "call_3", "reason": "write"}));
    let permissions = rq(4, "item/permissions/requestApproval", json!({"threadId": "th1", "turnId": "s1", "itemId": "call_4", "cwd": "/work", "permissions": {}}));
    for (n, (id, frame, option)) in [(2, command_rq(2, "s1", Some(offered())), Some("accept")), (3, file, Some("accept")), (4, permissions, Some("deny")), (5, question_rq(5, "s1", false), None)].into_iter().enumerate() {
        for ours in [true, false] {
            let mut l = rig(launch(None, None));
            l.running("t1");
            l.line(spoke("t1"));
            l.line(sub(started("s1")));
            if !ours {
                l.line(completed("t1", "completed"));
            }
            let what = format!("request {n}, our turn runs: {ours}");
            l.line(sub(frame.clone()));
            assert_eq!((l.requests().len(), l.last_state().as_str()), (1, "blocked"), "{what}");
            assert_eq!(l.requests()[0]["native"]["params"]["turnId"], "s1", "{what}: the request whole");
            let seq = l.seq(0);
            match option {
                Some(o) => l.answer("a1", seq, o),
                None => l.answer_form("a1", seq, json!({"shade": ["Blue"]})),
            };
            l.r.wrote("a1");
            assert_eq!(l.replies().last().map(|r| r["id"].clone()), Some(json!(id)), "{what}");
            assert_eq!(l.settled(), [(seq, "answered".to_owned())], "{what}");
            l.line(sub(resolved_of(id)));
            assert_eq!(l.last_state(), if ours { "working" } else { "idle" }, "{what}");
            l.line(sub(completed("s1", "completed")));
            if ours {
                assert_eq!(l.last_state(), "working", "{what}");
                l.line(completed("t1", "completed"));
            }
            assert_eq!(l.last_state(), "idle", "{what}");
        }
    }
    // One nobody answers is withdrawn at Codex's own word.
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(sub(command_rq(2, "s1", Some(offered()))));
    l.line(sub(resolved_of(2)));
    assert_eq!(l.settled(), [(l.seq(0), "withdrawn".to_owned())]);
}

/// 5.5 (Lines; M20's shape). A denial inside a sub-agent is a card, and its retry names the
/// sub-agent's thread and turn. Red: the card left out; a retry of our own thread.
#[test]
fn a_denial_in_a_sub_agent_is_a_card_for_its_own_thread() {
    let mut l = rig(launch(None, None));
    l.running("t1");
    l.line(sub(review("denied", "s1")));
    assert_eq!((l.requests().len(), l.last_state().as_str()), (1, "working"));
    let seq = l.seq(0);
    l.answer("a1", seq, "approve_retry");
    let call = l.calls("thread/approveGuardianDeniedAction").pop().unwrap();
    assert_eq!((call["params"]["threadId"].as_str(), call["params"]["event"]["turn_id"].as_str()), (Some("th2"), Some("s1")));
}

/// 5.2 (Lines). What the adapter itself makes of a sub-agent's frames: an item its row, a request
/// that names no harness turn, and never the model's output of a turn. Red: `ModelOutput` of
/// the sub-agent's turn from its item or its question; that turn named by the request.
#[test]
fn a_sub_agent_s_frames_name_no_turn_to_the_core() {
    use workriver_sidecar::adapter::{Adapter, Fact, Out};
    let mut a = Codex::new(&launch(None, None), &environment());
    let mut out = Out::default();
    a.begin(&mut out);
    let mut read = |v: Value| a.read(v.to_string().as_bytes(), &mut out);
    read(json!({"id": 1, "result": {"userAgent": "workriver/0.179.0 (x)"}}));
    assert!(matches!(read(json!({"id": 2, "result": thread("th1")}))[..], [Fact::Up { .. }]));
    assert_eq!(read(spoke("t1")), [Fact::ModelOutput { turn: "t1".into() }], "ours");
    assert_eq!(read(sub(spoke("s1"))), []);
    assert!(matches!(&read(sub(item("started", "s1", command("c1", &["ls"]))))[..], [Fact::Output(e)] if e.kind == "tool"));
    assert!(matches!(&read(sub(question_rq(5, "s1", false)))[..], [Fact::Request(q)] if q.turn.is_none() && q.holds));
}
