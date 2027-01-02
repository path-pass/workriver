//! The Claude adapter and the real core, a step at a time, fed lines written here (sidecar.md
//! 5B, the kind "Lines", as `tests/codex.rs` for Codex). Each line is in a shape a checked
//! point of `tests/claude_real.rs` showed of 2.1.340 (5A.3) or the version named in the case,
//! or the vendor's schema where the doc says so. **A Lines case is evidence of the adapter's
//! rule, never of Claude**. Each case's doc says the break in the adapter that turns it red.

use std::ffi::OsString;
use std::path::Path;

use serde_json::{Value, json};
use workriver_sidecar::adapter::claude::Claude;
use workriver_sidecar::adapter::{Adapter, Command};
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::{FRAME, Item, PAGE_BYTES, Page, Read, Reader, Row};
use workriver_sidecar::launch::{Guide, Launch};
use workriver_sidecar::protocol::{FromDaemon, Live, ToDaemon};
use workriver_sidecar::testing::{Rig, picture};

/// The version the handshake gives: recorded and read by no rule.
const VERSION: &str = "2.1.340";

/// The flags of every line, before the model, the guide and the session (5A.3 row 1).
const LINE: [&str; 12] = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--replay-user-messages", "--permission-prompt-tool", "stdio", "--permission-mode", "auto"];

fn guide(hash: &str) -> Guide {
    Guide { hash: hash.into(), text: format!("GUIDE {hash}") }
}

fn launch(resume: Option<&str>, model: Option<&str>, guide: Option<Guide>) -> Launch {
    let mut l = workriver_sidecar::testing::launch(1, Path::new("/claude"), "ws://127.0.0.1:1/api/sidecar", Path::new("/work"));
    l.harness = "claude".into();
    l.resume = resume.map(str::to_owned);
    l.model = model.map(str::to_owned);
    l.guide = guide;
    l
}

/// The handshake's answer as f1 and 2.5.1 read it (five models, each `value` and
/// `resolvedModel`).
fn hello() -> Value {
    json!({"claude_code_version": VERSION, "current_permission_mode": "auto", "session_state": "idle", "account": {"apiKeySource": "ANTHROPIC_API_KEY", "apiProvider": "firstParty", "tokenSource": "none"}, "models": [
        {"value": "default", "resolvedModel": "claude-opus-5-5", "supportsAutoMode": true},
        {"value": "opus", "resolvedModel": "claude-opus-5-5", "supportsAutoMode": true},
        {"value": "fable", "resolvedModel": "claude-fable-5-2", "supportsAutoMode": true},
        {"value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "supportsAutoMode": true},
        {"value": "haiku", "resolvedModel": "claude-haiku-5-5", "supportsAutoMode": true}]})
}

struct Lines {
    r: Rig,
    _dir: tempfile::TempDir,
}

/// A rig of the Claude adapter, made directly, connected and with the harness started: the
/// adapter has written `initialize`.
fn rig(l: Launch) -> Lines {
    let dir = tempfile::tempdir().unwrap();
    let mut r = Rig::adapted(&dir.path().join("output.sqlite"), l.clone(), Box::new(Claude::new(&l)));
    r.records = true;
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    Lines { r, _dir: dir }
}

/// A frame of a stream event.
fn ev(event: Value) -> Value {
    json!({"type": "stream_event", "event": event, "session_id": "s", "parent_tool_use_id": null})
}

fn assistant(message: &str, block: Value) -> Value {
    json!({"type": "assistant", "message": {"id": message, "role": "assistant", "content": [block]}, "parent_tool_use_id": null, "session_id": "s"})
}

fn result(subtype: &str, is_error: bool, errors: Value) -> Value {
    json!({"type": "result", "subtype": subtype, "is_error": is_error, "errors": errors, "terminal_reason": "completed", "result": "the last text", "usage": {"input_tokens": 11, "output_tokens": 7}, "modelUsage": {"m": {"inputTokens": 11}}, "total_cost_usd": 0.01})
}

impl Lines {
    /// Every frame written, in order.
    fn writes(&self) -> Vec<Value> {
        self.r.written.iter().map(|(v, _)| v.clone()).collect()
    }

    /// The control requests written of `subtype`.
    fn controls(&self, subtype: &str) -> Vec<Value> {
        self.writes().into_iter().filter(|v| v["type"] == "control_request" && v["request"]["subtype"] == subtype).collect()
    }

    /// The prompts written, in order.
    fn prompts(&self) -> Vec<Value> {
        self.writes().into_iter().filter(|v| v["type"] == "user").collect()
    }

    fn line(&mut self, v: Value) -> Vec<Effect> {
        self.r.harness(v)
    }

    /// The success response to our last control request of `subtype`.
    fn respond(&mut self, subtype: &str, response: Value) -> Vec<Effect> {
        let id = self.controls(subtype).pop().unwrap_or_else(|| panic!("no {subtype} written"))["request_id"].clone();
        self.line(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}))
    }

    fn minute_after_rewind(&mut self) {
        self.respond(REWIND, json!({"rewound": true, "removedUserMessageUuids": [self.uuid()]}));
        self.r.step(Input::Timer(Timer::Minute));
    }

    fn up(&mut self) {
        self.respond("initialize", hello());
    }

    /// The rows of `kind` committed, the core's batch flushed first.
    fn rows(&mut self, kind: &str) -> Vec<Row> {
        self.flush();
        self.r.rows().into_iter().filter(|r| r.kind == kind).collect()
    }

    fn notices(&mut self) -> Vec<Value> {
        self.rows("notice").into_iter().map(|r| r.body).collect()
    }

    /// The frames kept with no fact, as they came.
    fn frames(&mut self) -> Vec<Value> {
        self.rows(FRAME).into_iter().filter_map(|r| r.raw.and_then(|b| serde_json::from_slice(&b).ok())).collect()
    }

    fn prompt(&mut self, id: &str, text: &str) {
        self.r.give(vec![workriver_sidecar::testing::prompt(id, 1, text)]);
    }

    /// The UUID of the last prompt written.
    fn uuid(&self) -> String {
        self.prompts().pop().expect("a prompt written")["uuid"].as_str().unwrap().to_owned()
    }

    /// `command_lifecycle` of `state` for `uuid`, as s1 and f6 read it.
    fn lifecycle(&mut self, state: &str, uuid: &str) -> Vec<Effect> {
        self.line(json!({"type": "command_lifecycle", "state": state, "command_uuid": uuid, "written_at": 1, "uuid": "x", "session_id": "s"}))
    }

    /// The last prompt's turn begun: lifecycle queued and started, init, status, the echo.
    fn begins(&mut self) {
        let uuid = self.uuid();
        self.lifecycle("queued", &uuid);
        self.lifecycle("started", &uuid);
        self.line(json!({"type": "system", "subtype": "init", "session_id": "s", "model": "claude-opus-5-5", "permissionMode": "auto"}));
        self.line(json!({"type": "system", "subtype": "status", "status": null}));
        self.line(json!({"type": "user", "isReplay": true, "uuid": uuid, "message": {"role": "user", "content": "x"}}));
    }

    /// One text block of message `m` at `index`, streamed in two deltas, then its frame.
    fn text_block(&mut self, m: &str, index: u64, text: &str) {
        self.line(ev(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}})));
        let (a, b) = text.split_at(text.len() / 2);
        self.line(ev(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": a}})));
        self.line(ev(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": b}})));
        self.line(assistant(m, json!({"type": "text", "text": text})));
        self.line(ev(json!({"type": "content_block_stop", "index": index})));
    }

    fn message_start(&mut self, m: &str) {
        self.line(ev(json!({"type": "message_start", "message": {"id": m, "type": "message", "role": "assistant", "content": [], "usage": {"input_tokens": 1}}})));
    }

    fn message_end(&mut self) {
        self.line(ev(json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}})));
        self.line(ev(json!({"type": "message_stop"})));
    }

    fn flush(&mut self) {
        self.r.step(Input::Timer(Timer::Flush));
    }

    fn turn_rows(&mut self) -> Vec<Value> {
        self.rows("turn").into_iter().map(|r| r.body).filter(|b| b["phase"] == "ended").collect()
    }
}

fn args(c: &Command) -> Vec<String> {
    c.args.iter().map(|a: &OsString| a.to_string_lossy().into_owned()).collect()
}

/// What the agent is told after a compaction, word for word (5.4).
const REMINDER: &str = "Your context was compacted. Before you go on, run `workriver brief`: what it says holds now, not what the summary kept of it.";

/// [`LINE`], the settings with the hook after a compaction, and `more`.
fn line_with(more: &[&str]) -> Vec<String> {
    let hook = json!({"hooks": {"SessionStart": [{"matcher": "compact", "hooks": [{"type": "command", "command": format!("echo '{REMINDER}'")}]}]}});
    LINE.iter().chain(&["--settings", &hook.to_string()]).chain(more).map(|s| s.to_string()).collect()
}

// ---- the session ------------------------------------------------------------------------

/// The command (5A.3 rows 1, 2, 17). The line, the hook after a compaction, the model and the
/// guide's text (a launch with no guide: no such argument), then at a start `--session-id` of a
/// UUID the adapter made, at a resume `--resume` (`--session-id` with it is refused). Nothing is
/// removed from the environment (f4). Red: a resume without the guide, which the session loses
/// at its next compaction (s16), or with a session id; a start or a resume without the hook, or
/// with a hook for another event; a session id that is no UUID; a mode other than `auto`.
#[test]
fn the_command_at_a_start_and_at_a_resume() {
    let l = launch(None, Some("sonnet"), Some(guide("g1")));
    let start = Claude::new(&l).command(&l);
    assert_eq!(start.program, Path::new("/claude"));
    assert!(start.remove.is_empty());
    let a = args(&start);
    let id = a.last().unwrap().clone();
    assert!(uuid::Uuid::parse_str(&id).is_ok(), "{id}");
    assert_eq!(a, line_with(&["--model", "sonnet", "--append-system-prompt", "GUIDE g1", "--session-id", &id]));
    assert_ne!(args(&Claude::new(&l).command(&l)).last(), Some(&id), "each adapter its own session");
    let l = launch(Some("s-old"), None, Some(guide("g1")));
    assert_eq!(args(&Claude::new(&l).command(&l)), line_with(&["--append-system-prompt", "GUIDE g1", "--resume", "s-old"]));
    let l = launch(None, None, None);
    let a = args(&Claude::new(&l).command(&l));
    assert_eq!(a, line_with(&["--session-id", a.last().unwrap()]));
    let l = launch(Some("s-old"), None, None);
    assert_eq!(args(&Claude::new(&l).command(&l)), line_with(&["--resume", "s-old"]));
}

/// The hook's command, run by a shell, prints the sentence and nothing else. Red: a word of it
/// the shell reads as its own (the backquotes run a command).
#[test]
fn the_hook_after_a_compaction_prints_the_sentence() {
    let l = launch(None, None, None);
    let a = args(&Claude::new(&l).command(&l));
    let settings = a.iter().position(|x| x == "--settings").map(|i| &a[i + 1]).expect("settings given");
    let settings: Value = serde_json::from_str(settings).unwrap();
    let command = settings["hooks"]["SessionStart"][0]["hooks"][0]["command"].as_str().unwrap();
    let out = std::process::Command::new("/bin/sh").args(["-c", command]).env_clear().output().unwrap();
    assert!(out.status.success());
    assert_eq!((String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap()), (format!("{REMINDER}\n"), String::new()));
}

/// Claude can resume the session once the first prompt produces model output.
#[test]
fn claude_resumes_after_model_output_and_starts_fresh_after_queued_or_started() {
    for cut in ["queued", "started", "content_block_start"] {
        let mut x = rig(launch(None, None, None));
        x.up();
        let session = x.rows("launch")[0].body["session"].as_str().unwrap().to_owned();
        x.prompt("prompt:m1/human", "hello");
        let uuid = x.uuid();
        x.lifecycle("queued", &uuid);
        if cut != "queued" {
            x.lifecycle("started", &uuid);
        }
        if cut == "content_block_start" {
            x.message_start("m");
            x.line(ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})));
        }
        let Lines { r, _dir } = x;
        drop(r);
        let mut l = launch(Some(&session), None, None);
        l.generation = 2;
        let mut next = Rig::hosted(&_dir.path().join("output.sqlite"), l, |l| Box::new(Claude::new(l)));
        next.step(Input::Connected);
        let command = next.give(vec![]).into_iter().find_map(|e| match e {
            Effect::StartHarness(c) => Some(args(&c)),
            _ => None,
        }).expect("the next start");
        if cut == "content_block_start" {
            assert_eq!(command, line_with(&["--resume", &session]), "{cut}");
        } else {
            let id = command.last().unwrap();
            assert_eq!(command, line_with(&["--session-id", id]), "{cut}");
            assert_ne!(id, &session);
        }
    }
}

/// "Up" at the handshake's answer, before any input (5A.3 row 2): the session given on the
/// command line, the version, the model the launch names resolved by the handshake's `models`
/// (none named: unknown; one no entry names: as given), the guide's hash for a new session;
/// a resume is up on its session with no guide, though its command gives one: until a compaction
/// the session holds its old one (s16). Red: up taken from `system/init`; a model guessed for an
/// unknown name; a guide reported of a resumed session.
#[test]
fn up_at_the_handshake_with_the_session_the_version_and_the_model() {
    for (model, runs) in [(None, None), (Some("sonnet"), Some("claude-sonnet-5-5")), (Some("claude-sonnet-5-5[1m]"), Some("claude-sonnet-5-5[1m]"))] {
        let l = launch(None, model, Some(guide("g1")));
        let mut x = rig(l.clone());
        assert_eq!(x.controls("initialize").len(), 1);
        x.up();
        let launch = &x.rows("launch")[0].body;
        assert_eq!((launch["resumed"].as_bool(), launch["guide"].as_str(), launch["version"].as_str(), launch["model"].as_str()), (Some(false), Some("g1"), Some(VERSION), runs), "{model:?}");
        assert!(uuid::Uuid::parse_str(launch["session"].as_str().unwrap()).is_ok());
    }
    let mut x = rig(launch(Some("s-old"), None, Some(guide("g1"))));
    x.up();
    let launch = &x.rows("launch")[0].body;
    assert_eq!((launch["session"].as_str(), launch["resumed"].as_bool()), (Some("s-old"), Some(true)));
    assert!(launch.get("guide").is_none());
    assert!(launch["model"].is_null());
}

/// With no --model, Claude Code's settings can select Haiku while the list's default is
/// Opus. Red: the daemon learns the list's choice, or misses the session's on reconnect.
#[test]
fn the_session_reports_its_configured_model_with_the_first_input() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let session = x.rows("launch")[0].body["session"].clone();
    x.prompt("p1", "hello");
    x.lifecycle("started", &x.uuid());
    x.line(json!({"type": "system", "subtype": "init", "session_id": session, "model": "claude-haiku-5-5", "permissionMode": "auto"}));
    assert!(x.r.sent.iter().any(|f| matches!(f, ToDaemon::State { state: Live::Working, turn: 1, runs_model: Some(m), .. } if m == "claude-haiku-5-5")));
    assert!(!x.r.sent.iter().any(|f| matches!(f, ToDaemon::State { runs_model: Some(m), .. } if m == "claude-opus-5-5")));
    x.r.step(Input::Disconnected);
    x.r.step(Input::Connected);
    assert!(matches!(x.r.sent.last(), Some(ToDaemon::Hello(h)) if h.runs_model.as_deref() == Some("claude-haiku-5-5")));
}

/// Red: drawing a model line on every input, or missing a change of model.
#[test]
fn only_a_new_or_changed_model_writes_a_state_and_reports_it() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let session = x.rows("launch")[0].body["session"].clone();
    for (id, model, changed) in [("p1", "claude-haiku-5-5", true), ("p2", "claude-haiku-5-5", false), ("p3", "claude-sonnet-5-5", true)] {
        x.prompt(id, "hello");
        x.lifecycle("started", &x.uuid());
        let effects = x.line(json!({"type": "system", "subtype": "init", "session_id": session, "model": model, "permissionMode": "auto"}));
        let mut rows = Vec::new();
        let mut reports = Vec::new();
        for effect in &effects {
            match effect {
                Effect::Commit(tx) => rows.extend(tx.rows.iter().filter(|r| r.kind == "state").map(|r| r.body["runs_model"].as_str())),
                Effect::Send(ToDaemon::State { runs_model, .. }) => reports.push(runs_model.as_deref()),
                _ => {}
            }
        }
        let expected = if changed { vec![Some(model)] } else { vec![] };
        assert_eq!(rows, expected, "{id} rows");
        assert_eq!(reports, expected, "{id} reports");
        x.line(result("success", false, json!([])));
    }
}

/// An error response to `initialize` (the vendor's schema, `ControlErrorResponse`: none was
/// seen) is the launch's failure, its reason Claude's words. Red: the start left to its
/// deadline; a reason of workriver's own.
#[test]
fn an_error_answer_to_the_handshake_fails_the_launch_in_its_words() {
    let mut x = rig(launch(None, None, None));
    let id = x.controls("initialize")[0]["request_id"].clone();
    let effects = x.line(json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": "the words"}}));
    assert!(effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert!(x.rows("launch").is_empty());
    assert_eq!(x.notices(), vec![json!({"text": "the words", "level": "error"})]);
    exited(&mut x);
    let row = x.r.rows().pop().unwrap();
    assert_eq!(row.kind, "stopped");
    assert!(row.body.get("no_session").is_none());
    assert_eq!(serde_json::to_value(x.r.sent.last().unwrap()).unwrap(),
        json!({"method":"stopped", "params":{"seq":row.seq, "reason":"the words"}}));
}

fn exited(x: &mut Lines) {
    x.r.step(Input::Ended { reason: Some("exit 1".into()), group: Default::default(), unlisted: false,
        left: std::time::Duration::from_secs(5), leader_gone: true });
}

/// The pre-handshake result of a missing resume target (5B.2).
fn missing_session() -> Value {
    json!({"type":"result", "subtype":"error_during_execution", "is_error":true,
        "errors":["No conversation found with session ID: old"],
        "startup_failure_reason":"resume_target_not_found"})
}

/// A different explicit reason wins over the words, and neither is a launch failure after "up".
#[test]
fn only_a_missing_session_before_up_ends_a_resume() {
    for (resume, up, code, words, ends) in [
        (Some("old"), false, Some("resume_target_not_found"), "different wording", true),
        (Some("old"), false, None, "No conversation found with session ID: old", true),
        (Some("old"), false, Some("other"), "No conversation found", false),
        (Some("old"), false, None, "another error", false),
        (None, false, Some("resume_target_not_found"), "No conversation found", false),
        (Some("old"), true, Some("resume_target_not_found"), "No conversation found", false),
    ] {
        let mut x = rig(launch(resume, None, None));
        if up { x.up() }
        let mut frame = missing_session();
        frame["errors"] = json!(["first", words]);
        match code {
            Some(c) => frame["startup_failure_reason"] = json!(c),
            None => { frame.as_object_mut().unwrap().remove("startup_failure_reason"); }
        }
        let effects = x.line(frame);
        assert_eq!(effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })), ends, "{resume:?} {up} {code:?} {words}");
        if ends {
            exited(&mut x);
            assert_eq!(x.r.rows().last().unwrap().body["no_session"], true);
        }
    }
}

/// Dropping the flag in the file or either path from the row to the wire loses the retry.
#[test]
fn a_missing_session_is_reported_live_and_after_events_arrives_late() {
    for late in [false, true] {
        let mut x = rig(launch(Some("old"), None, None));
        if late {
            x.r.step(Input::Disconnected);
            x.r.step(Input::Connected);
            x.r.give(vec![]);
        }
        x.line(missing_session());
        exited(&mut x);
        let row = x.r.rows().pop().unwrap();
        assert_eq!(row.kind, "stopped");
        assert_eq!(row.body["no_session"], true);
        if late {
            assert!(matches!(x.r.sent.last(), Some(ToDaemon::Hello(_))));
            x.r.frame(FromDaemon::Events { after: 0 });
        }
        let frame = serde_json::to_value(x.r.sent.last().unwrap()).unwrap();
        assert_eq!(frame, json!({"method":"stopped", "params":{"seq":row.seq, "no_session":true,
            "reason":"No conversation found with session ID: old"}}));
        assert_eq!(x.r.exited, Some(0));
    }
}

/// What the adapter does not know is an `other` row, whole; a line that is not JSON is one too,
/// and so is a limit event outside a turn, a lifecycle of a state not shown, and
/// a frame of a turn when none of ours is open. A known frame read for nothing (`system/init` without a model,
/// `command_lifecycle` `started` of a UUID not ours) keeps its frame row and gives nothing.
/// Red: a frame dropped; a known frame read for something.
#[test]
fn what_the_adapter_does_not_know_is_an_other_row() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let unknown = json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Bash"}});
    let hook = json!({"type": "system", "subtype": "hook_started", "hook_name": "h"});
    let limit = json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed"}});
    let state = json!({"type": "command_lifecycle", "state": "paused", "command_uuid": "u"});
    let outside = ev(json!({"type": "message_start", "message": {"id": "m"}}));
    for f in [&unknown, &hook, &limit, &state, &outside] {
        x.line(f.clone());
    }
    x.r.step(Input::Line(b"not json at all".to_vec()));
    let others: Vec<Value> = x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect();
    assert_eq!(others, vec![unknown, hook, limit, state, outside, json!("not json at all")]);
    let quiet = [json!({"type": "system", "subtype": "init", "session_id": "s"}), json!({"type": "command_lifecycle", "state": "started", "command_uuid": "not-ours"})];
    for f in &quiet {
        x.line(f.clone());
    }
    let frames = x.frames();
    assert!(quiet.iter().all(|f| frames.contains(f)), "{frames:?}");
    assert!(x.rows("turn").is_empty(), "a lifecycle not ours begins nothing");
}

// ---- what runs in the background --------------------------------------------------------

/// A frame of the list, as 2.1.354 sends it at each change: whole, each time.
fn list(tasks: Value) -> Value {
    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks, "uuid": "u", "session_id": "s"})
}

fn shell(description: &str) -> Value {
    json!({"task_id": "b1", "run_id": "r1", "task_type": "local_bash", "description": description, "start_time": 1})
}

/// Each list replaces the one before it, and its frame stays the one row it was. Red: the list
/// added to the one before; a list with no command that leaves the last one; the row lost.
#[test]
fn the_list_of_background_tasks_says_what_runs_now() {
    let mut x = rig(launch(None, None, None));
    x.up();
    for (tasks, want) in [
        (json!([shell("Wait five seconds")]), Some(("Wait five seconds", 1))),
        (json!([shell("Wait five seconds"), shell("Build it")]), Some(("Wait five seconds", 2))),
        (json!([shell("Build it")]), Some(("Build it", 1))),
        (json!([]), None),
    ] {
        x.line(list(tasks.clone()));
        assert_eq!(x.r.in_background(), want.map(|(t, n)| (t.to_owned(), n)), "{tasks}");
    }
    assert_eq!(x.rows("other").len(), 4);
}

/// Only shell commands count, and none the harness runs for itself (`ambient`); not a
/// sub-agent, nor a workflow. Red: any entry counted.
#[test]
fn only_shell_commands_of_the_list_count() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let of = |kind: &str| json!({"task_id": "a1", "task_type": kind, "description": "not a command"});
    let mut ambient = shell("the harness's own");
    ambient["ambient"] = json!(true);
    x.line(list(json!([of("local_agent"), ambient.clone(), of("local_workflow"), shell("Build it"), json!("no entry"), shell("Test it")])));
    assert_eq!(x.r.in_background(), Some(("Build it".into(), 2)));
    x.line(list(json!([of("local_agent"), ambient])));
    assert_eq!(x.r.in_background(), None);
}

/// The text is the first that an entry has. Measured of 2.1.354: a command the model gave no
/// description has the whole command as its `description`. Entries with no text count; when
/// none has one, nothing is shown. Red: the first entry's text taken though blank.
#[test]
fn the_first_text_of_the_list_is_shown_and_every_command_counted() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let mut nameless = shell("");
    nameless.as_object_mut().unwrap().remove("description");
    x.line(list(json!([shell("  \n "), nameless.clone(), shell("sleep 5; echo done")])));
    assert_eq!(x.r.in_background(), Some(("sleep 5; echo done".into(), 3)));
    x.line(list(json!([shell(" "), nameless])));
    assert_eq!(x.r.in_background(), None);
}

/// A list that cannot be read is not an empty one: the log says so, with nothing of the frame,
/// and what runs is not known. Red: no word of it; the frame's words in the log.
#[test]
fn an_unreadable_list_of_background_tasks_is_logged_and_shows_nothing() {
    let logs = |effects: &[Effect]| effects.iter().filter_map(|e| match e { Effect::Log(t) => Some(t.clone()), _ => None }).collect::<Vec<_>>();
    for bad in [json!("marker-7f3a"), json!({"marker-7f3a": 1}), Value::Null] {
        let mut x = rig(launch(None, None, None));
        x.up();
        assert!(logs(&x.line(list(json!([shell("Build it")])))).is_empty());
        assert!(x.r.in_background().is_some());
        let said = logs(&x.line(list(bad.clone())));
        assert!(matches!(&said[..], [t] if t.contains("background") && !t.contains("marker-7f3a")), "{said:?}");
        assert_eq!(x.r.in_background(), None, "{bad}");
    }
}

// ---- turns ------------------------------------------------------------------------------

/// A prompt is one `user` frame with a UUID of its own write and `priority: "later"` (5A.3 row
/// 3: one UUID per write; `later` waits for its own turn); a second write has a second UUID.
/// The guide, when the core asks (a resumed session whose recorded guide differs), goes before
/// the text. Red: a UUID reused; no `priority`; the guide after the text.
#[test]
fn a_prompt_is_one_frame_with_a_uuid_of_its_write() {
    let mut x = rig(launch(Some("s-old"), None, Some(guide("g1"))));
    x.up();
    x.prompt("p1", "hello");
    let p = x.prompts().pop().unwrap();
    assert_eq!(p, json!({"type": "user", "uuid": p["uuid"], "session_id": "", "parent_tool_use_id": null, "message": {"role": "user", "content": "GUIDE g1\n\nhello"}, "priority": "later"}));
    x.begins();
    x.line(result("success", false, json!([])));
    x.prompt("p2", "again");
    let ps = x.prompts();
    assert_eq!(ps.len(), 2);
    assert_ne!(ps[0]["uuid"], ps[1]["uuid"]);
    assert!(ps.iter().all(|p| uuid::Uuid::parse_str(p["uuid"].as_str().unwrap()).is_ok()));
}

/// `command_lifecycle` `started` of our prompt names the turn as the message's; it ends nothing,
/// nor does the echo (5A.3 rows 3, 4; f6: it comes before the model is asked). The first
/// block's start is the message's `effect`, once; the `result` ends the turn with its usage.
/// Red: a turn ended at the start or at the echo; the turn not named by the prompt's UUID (no
/// end at the result); the usage lost.
#[test]
fn the_start_names_the_turn_and_the_first_block_takes_effect() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "hello");
    let uuid = x.uuid();
    x.begins();
    assert_eq!(x.r.states("p1"), vec!["begun"]);
    x.message_start("msg_1");
    x.text_block("msg_1", 0, "hi there");
    x.text_block("msg_1", 1, "and more");
    x.message_end();
    assert_eq!(x.r.states("p1"), vec!["begun", "effect"]);
    x.line(result("success", false, json!([])));
    x.lifecycle("completed", &uuid);
    let end = x.turn_rows().pop().unwrap();
    assert_eq!(end["how"], "finished");
    assert_eq!(end["usage"], json!({"usage": {"input_tokens": 11, "output_tokens": 7}, "modelUsage": {"m": {"inputTokens": 11}}, "total_cost_usd": 0.01}));
    assert!(end.get("why").is_none());
}

/// A stop: the interrupt, written as soon as the turn has begun, before any echo or output
/// (s5: an interrupt then ends the turn before the model replies, with no echo); the turn's
/// `result` `error_during_execution` is `Interrupted`, the stop `effect`, the message
/// `no_output`. Red: a stop held until an echo; the end taken for a failure.
#[test]
fn a_stop_before_the_model_replies_interrupts_the_turn() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "hello");
    let uuid = x.uuid();
    x.lifecycle("started", &uuid);
    x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    let interrupt = x.controls("interrupt");
    assert_eq!(interrupt.len(), 1, "written at once");
    let id = interrupt[0]["request_id"].clone();
    x.line(json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": {"still_queued": []}}}));
    x.line(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0}));
    assert_eq!(x.r.states("p1"), vec!["begun", "not_done:no_output"]);
    assert_eq!(x.r.states("s1").last().map(String::as_str), Some("effect"));
    assert_eq!(x.turn_rows().pop().unwrap()["how"], "interrupted");
    assert!(x.notices().is_empty(), "an interrupted turn is no failure");
}

/// No prompt of ours waits in the CLI's queue when an interrupt is written (5B.1, the stop):
/// a second message given while a turn runs is not written; the stop's interrupt is written
/// while it runs; the second is written only once the turn's `result` is read. Red: a second
/// prompt written before the result (an interrupt would then meet it queued).
#[test]
fn the_next_prompt_waits_for_the_result_and_never_meets_an_interrupt() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "first");
    x.begins();
    x.r.give(vec![workriver_sidecar::testing::prompt("p2", 2, "second")]);
    x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    assert_eq!(x.controls("interrupt").len(), 1, "the interrupt written while the turn runs");
    assert_eq!(x.prompts().len(), 1, "the second not written while the turn runs");
    x.line(result("success", false, json!(null)));
    let prompts = x.prompts();
    assert_eq!(prompts.len(), 2, "the second written after the result");
    assert_eq!(prompts[1]["message"]["content"], "second");
    let writes = x.writes();
    let at = |f: &dyn Fn(&Value) -> bool| writes.iter().position(|v| f(v)).unwrap();
    assert!(at(&|v| v["type"] == "control_request" && v["request"]["subtype"] == "interrupt") < at(&|v| v["type"] == "user" && v["message"]["content"] == "second"));
}

/// A `result` marked an error is a failed turn, its `errors` a shown notice (4.5; 5A.3 row 6:
/// `success` with `is_error`, as `auto` unable to check an action gave). The message took
/// effect at its output all the same. Red: a turn marked an error taken as completed, or its
/// words lost.
#[test]
fn a_result_marked_an_error_is_a_failed_turn_with_its_words() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "run it");
    x.begins();
    x.message_start("msg_1");
    x.text_block("msg_1", 0, "trying");
    let words = "Auto mode could not check some actions Claude tried, so they did not run: Bash. To run them, use another permission mode. [auto_mode_unchecked]";
    x.line(result("success", true, json!([words])));
    assert_eq!(x.r.states("p1"), vec!["begun", "effect"]);
    assert_eq!(x.notices(), vec![json!({"text": words, "level": "error", "show": true})]);
    let end = x.turn_rows().pop().unwrap();
    assert_eq!((end["how"].as_str(), end["why"].as_str()), (Some("finished"), Some("failed")));
}

/// A `result` while no turn of ours is open (a failed resume's, before it exits; a turn the CLI
/// started by itself, s9) ends nothing and says nothing. Red: a turn ended that never began.
#[test]
fn a_result_with_no_turn_open_says_nothing() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let r = json!({"type": "result", "is_error": true, "result": "no turn"});
    x.line(r.clone());
    assert!(x.rows("turn").is_empty());
    assert!(x.frames().contains(&r));
    assert!(x.notices().is_empty());
    assert!(x.rows("other").is_empty());
}

/// Synthetic results exercise the adapter's contract. Requiring a known subtype or a full
/// usage record would leave the next prompt waiting. A bare result must end its turn too.
#[test]
fn any_result_ends_the_turn_and_releases_the_next_prompt() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "hello");
    x.begins();
    x.r.give(vec![workriver_sidecar::testing::prompt("p2", 2, "next")]);
    assert_eq!(x.prompts().len(), 1);
    x.line(json!({"type": "result", "subtype": "error_max_turns", "is_error": true, "result": "turn limit reached", "errors": ["", ""], "usage": {"input_tokens": 4}, "modelUsage": false}));
    assert_eq!(x.prompts().len(), 2);
    assert_eq!(x.prompts()[1]["message"]["content"], "next");
    let end = x.turn_rows().pop().unwrap();
    assert_eq!(end["why"], "failed");
    assert_eq!(end["usage"], json!({"usage": {"input_tokens": 4}}));
    assert_eq!(x.notices(), vec![json!({"text": "turn limit reached", "level": "error", "show": true})]);

    x.begins();
    x.line(json!({"type": "result"}));
    let ends = x.turn_rows();
    assert_eq!(ends.len(), 2);
    assert_eq!(ends[1]["how"], "finished");
    assert!(ends[1].get("why").is_none());
    assert!(ends[1]["usage"].is_null());
}

/// Both s13's manual boundary (5A.3 row 15) and the automatic one from
/// `compaction_at_the_automatic_limit` on 2.1.354 count. Red: either kept as a frame only.
#[test]
fn a_compact_boundary_is_a_compaction() {
    for trigger in ["manual", "auto"] {
        let mut x = rig(launch(None, None, None));
        x.up();
        x.line(json!({"type": "system", "subtype": "compact_boundary", "compact_metadata": {"trigger": trigger}}));
        assert_eq!(x.rows("compacted").len(), 1, "{trigger}");
    }
}

// ---- items ------------------------------------------------------------------------------

/// One message of three blocks (s1: thinking, text, a tool use; each `assistant` frame holds
/// its open block): three items named `<message>:<index>`, as `reasoning`, `message` and
/// `tool` rows; the deltas are `delta` rows of their block that keep no frame; the tool's
/// result completes its row. Red: a block named by another's index; a delta keeping its frame.
#[test]
fn three_blocks_of_one_message_are_three_items() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "read it");
    x.begins();
    x.message_start("msg_3");
    x.line(ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": ""}})));
    x.line(ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "hmm"}})));
    x.line(ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig"}})));
    x.line(assistant("msg_3", json!({"type": "thinking", "thinking": "hmm", "signature": "sig"})));
    x.line(ev(json!({"type": "content_block_stop", "index": 0})));
    x.text_block("msg_3", 1, "reading");
    x.line(ev(json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {}}})));
    x.line(ev(json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"file_path\":\"a\"}"}})));
    x.line(assistant("msg_3", json!({"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"file_path": "a"}})));
    x.line(ev(json!({"type": "content_block_stop", "index": 2})));
    x.message_end();
    x.line(json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "the text", "is_error": false}]}, "parent_tool_use_id": null}));
    x.flush();
    assert_eq!(x.r.states("p1"), vec!["begun", "effect"], "effect once");
    let mut body = |k: &str| x.rows(k).into_iter().map(|r| r.body).collect::<Vec<_>>();
    assert_eq!(body("reasoning"), vec![json!({"item": "msg_3:0", "text": "hmm"})]);
    assert_eq!(body("message"), vec![json!({"item": "msg_3:1", "text": "reading"})]);
    assert_eq!(body("tool"), vec![
        json!({"item": "msg_3:2", "call": "toolu_1", "tool": "other", "phase": "started", "title": "Read", "input": {"file_path": "a"}}),
        json!({"item": "msg_3:2", "call": "toolu_1", "tool": "other", "phase": "completed", "output": "the text", "error": false}),
    ]);
    let deltas = x.rows("delta");
    let items: std::collections::BTreeSet<String> = deltas.iter().map(|r| r.body["item"].as_str().unwrap().to_owned()).collect();
    assert_eq!(items.into_iter().collect::<Vec<_>>(), ["msg_3:0", "msg_3:1", "msg_3:2"]);
    let text: String = deltas.iter().filter(|r| r.body["item"] == "msg_3:1").map(|r| r.body["text"].as_str().unwrap()).collect();
    assert_eq!(text, "reading");
    // Each says what its text is a piece of (4.3): the thinking's, the text's, the tool use's input.
    let of: std::collections::BTreeSet<(String, String)> = deltas.iter().map(|r| (r.body["item"].as_str().unwrap().to_owned(), r.body["of"].as_str().unwrap_or_default().to_owned())).collect();
    // Each of the page's type, whose reader fails at once on any other.
    let page = workriver_sidecar::testing::page_delta_of();
    assert!(of.iter().all(|(_, o)| page.contains(o)), "{of:?} against the page's DeltaOf {page:?}");
    assert_eq!(of.into_iter().collect::<Vec<_>>(), [("msg_3:0".into(), "reasoning".into()), ("msg_3:1".into(), "message".into()), ("msg_3:2".into(), "input".into())]);
    assert!(deltas.iter().all(|r| r.raw.is_none()), "a delta keeps no frame");
    assert!(!x.frames().iter().any(|f| f["event"]["type"] == "content_block_delta"));
}

/// A delta of the open block loses its frame only for a piece that is kept (4.1): one of a kind
/// that gives none, or of a known kind without its text, is the frame, whole. The kinds are the
/// vendor's schema's (`RawContentBlockDelta` of its SDK) and one nobody knows. A signature alone
/// leaves nothing: the block's `assistant` frame has it. Red: every delta of the open block said
/// to be streamed, so that one with no piece left no row and no frame.
#[test]
fn a_delta_with_no_piece_is_kept_whole() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "go");
    x.begins();
    x.message_start("msg_1");
    x.line(ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})));
    let of = |delta: Value| ev(json!({"type": "content_block_delta", "index": 0, "delta": delta}));
    let strange = [
        json!({"type": "citations_delta", "citation": {"type": "char_location", "cited_text": "a"}}),
        json!({"type": "compaction_delta", "content": "the summary", "encrypted_content": null}),
        json!({"type": "later_delta", "text": "a kind nobody knows", "more": 1}),
        json!({"type": "text_delta", "text": null}),
        json!({"type": "thinking_delta", "text": "not its field"}),
        json!({"text": "of no kind"}),
    ]
    .map(of);
    for frame in &strange {
        x.line(frame.clone());
    }
    x.line(of(json!({"type": "signature_delta", "signature": "sig"})));
    x.line(of(json!({"type": "text_delta", "text": "kept"})));
    let others = x.rows("other");
    assert_eq!(others.iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), strange);
    assert_eq!(others.iter().map(|r| r.raw.clone().unwrap()).collect::<Vec<_>>(), strange.iter().map(|f| f.to_string().into_bytes()).collect::<Vec<_>>());
    assert_eq!(x.rows("delta").into_iter().map(|r| r.body).collect::<Vec<_>>(), [json!({"item": "msg_1:0", "of": "message", "text": "kept"})]);
    assert!(!x.frames().iter().any(|f| f["event"]["type"] == "content_block_delta"));
}

/// `thinking_tokens`, a count while the model thinks that says nothing to a reader, is a `frame`
/// row that holds it whole and gives nothing up (4.1, 5B.3), by its exact name alone: another
/// subtype, a kind nobody knows and a stream event outside a turn are `other` rows, whole. Red:
/// the count as an `other` row; a name that only begins like it taken for it.
#[test]
fn a_count_of_thinking_tokens_is_a_frame_row_and_what_is_unknown_is_not() {
    let mut x = rig(launch(None, None, None));
    x.up();
    let count = json!({"type": "system", "subtype": "thinking_tokens", "estimated_tokens": 50, "estimated_tokens_delta": 50, "session_id": "s"});
    let unknown = [
        json!({"type": "system", "subtype": "thinking_tokens_v2", "estimated_tokens": 50}),
        json!({"type": "thinking_tokens", "estimated_tokens": 50}),
        json!({"type": "system", "subtype": "unheard_of"}),
        ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "of no turn"}})),
    ];
    let before = x.frames().len();
    x.line(count.clone());
    for frame in &unknown {
        x.line(frame.clone());
    }
    assert_eq!(x.frames()[before..], [count]);
    assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), unknown);
}

/// A turn with one tool use `toolu_<n>` for each of `inputs`, each reported started.
fn using_tools(inputs: &[Value]) -> Lines {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "go");
    x.begins();
    x.message_start("msg_1");
    for (i, input) in inputs.iter().enumerate() {
        let id = format!("toolu_{i}");
        x.line(ev(json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": id, "name": "Read", "input": {}}})));
        x.line(assistant("msg_1", json!({"type": "tool_use", "id": id, "name": "Read", "input": input})));
        x.line(ev(json!({"type": "content_block_stop", "index": i})));
    }
    x
}

/// The frame of the results of tool uses `toolu_0`, `toolu_1`, ..., `session` its one free text.
fn results(contents: &[Value], session: &str) -> Value {
    let blocks: Vec<Value> = contents.iter().enumerate().map(|(i, c)| json!({"type": "tool_result", "tool_use_id": format!("toolu_{i}"), "content": c, "is_error": false})).collect();
    json!({"type": "user", "message": {"role": "user", "content": blocks}, "parent_tool_use_id": null, "session_id": session})
}

fn image(source: Value) -> Value {
    json!({"type": "image", "source": source})
}

/// A picture a tool returned is in the frame its row keeps, and not in its `body` a second time
/// (4.1): `bytes` and `sha256` are there in place of `data`, and are of what the frame holds;
/// `pictures` names the blocks. Red: the picture's base64 in the body; a block changed that the
/// row does not name.
#[test]
fn a_picture_a_tool_returned_is_in_its_rows_frame_alone() {
    let (data, sha256) = picture(5000);
    let mut x = using_tools(&[json!({})]);
    let text = json!({"type": "text", "text": "two pictures"});
    let source = json!({"type": "base64", "media_type": "image/png", "data": data});
    let frame = results(&[json!([image(source.clone()), text, image(source)])], "s");
    x.line(frame.clone());
    let row = x.rows("tool").pop().unwrap();
    let short = image(json!({"type": "base64", "media_type": "image/png", "bytes": 5000, "sha256": sha256}));
    assert_eq!(row.body, json!({"item": "msg_1:0", "call": "toolu_0", "tool": "other", "phase": "completed", "output": [short, text, short], "pictures": [0, 2], "error": false}));
    assert_eq!(row.raw.as_deref(), Some(frame.to_string().as_bytes()));
    let kept: Value = serde_json::from_slice(&row.raw.unwrap()).unwrap();
    assert_eq!(kept["message"]["content"][0]["content"][0]["source"]["data"], data);
}

/// What is not exactly such a picture stays as it came (4.1): a `data` that is no base64 or not
/// above 4 KiB, a field more, another type. Red: a block changed that the frame alone explains.
#[test]
fn a_block_that_is_not_exactly_a_picture_stays() {
    let (data, _) = picture(5000);
    let of = |data: &str| json!({"type": "base64", "media_type": "image/png", "data": data});
    let with = |mut v: Value, k: &str, to: Value| {
        v[k] = to;
        v
    };
    let (short, _) = picture(3072);
    assert_eq!(short.len(), 4096);
    for content in [
        json!([image(of(&format!("{}*{}", &data[..9], &data[10..])))]),
        json!([image(of(&format!("{}\n{}", &data[..76], &data[76..])))]),
        json!([image(of(data.trim_end_matches('=')))]),
        json!([image(of(&short))]),
        json!([image(with(of(&data), "more", json!(1)))]),
        json!([with(image(of(&data)), "more", json!(1))]),
        json!([image(with(of(&data), "media_type", json!("application/pdf")))]),
        json!([image(with(of(&data), "media_type", json!("image/")))]),
        json!([image(with(of(&data), "type", json!("url")))]),
        json!([with(image(of(&data)), "type", json!("document"))]),
        json!([[image(of(&data))]]),
        image(of(&data)),
        json!(data),
    ] {
        let mut x = using_tools(&[json!({})]);
        x.line(results(std::slice::from_ref(&content), "s"));
        let row = x.rows("tool").pop().unwrap();
        assert!(row.body["output"] == content && row.body.get("pictures").is_none() && row.raw.is_some(), "{}", row.body.to_string().chars().take(300).collect::<String>());
    }
    // One above the bound goes, and is the one named: not its neighbour, nor what a tool said
    // that looks like a picture taken out.
    let (above, sha256) = picture(3073);
    let said = image(json!({"type": "base64", "media_type": "image/png", "bytes": 3073, "sha256": sha256}));
    let mut x = using_tools(&[json!({})]);
    x.line(results(&[json!([image(of(&short)), said, image(of(&above))])], "s"));
    let body = x.rows("tool").pop().unwrap().body;
    assert!(body["output"] == json!([image(of(&short)), said, said]) && body["pictures"] == json!([2]), "{}", body["pictures"]);
}

/// Of several results in one frame the first row alone keeps it (4.1), so it alone may lose its
/// picture: the others have it nowhere else. Red: a picture gone from a row that keeps no frame.
#[test]
fn only_the_row_that_keeps_the_frame_loses_its_picture() {
    let (data, sha256) = picture(5000);
    let content = json!([image(json!({"type": "base64", "media_type": "image/png", "data": data}))]);
    let mut x = using_tools(&[json!({}), json!({})]);
    x.line(results(&[content.clone(), content.clone()], "s"));
    let rows = x.rows("tool").split_off(2);
    assert_eq!((&rows[0].body["output"][0]["source"]["sha256"], &rows[0].body["pictures"]), (&json!(sha256), &json!([0])));
    assert!(rows[0].raw.is_some() && rows[1].raw.is_none());
    assert!(rows[1].body["output"] == content && rows[1].body.get("pictures").is_none());
}

/// A row that with its frame is above a page's 4 MiB gives a page its sizes alone, so there a
/// picture stays in the body (4.1). At the bound the reader gives the row whole, its frame with
/// it. Red: a picture gone whose frame no page shows; a bound that is not the reader's, as one
/// that leaves out the field that names the blocks.
#[test]
fn a_picture_whose_row_fits_no_page_stays() {
    let (data, sha256) = picture(3_140_000);
    let content = json!([image(json!({"type": "base64", "media_type": "image/png", "data": data}))]);
    // `pad`: more bytes of the frame, which are in no body.
    let read = |pad: usize| {
        let mut x = using_tools(&[json!({})]);
        x.line(results(std::slice::from_ref(&content), &"s".repeat(pad)));
        x.flush();
        // The reader takes no path through a link, which macOS's temporary directory is.
        let file = x.r.path.canonicalize().unwrap();
        let rows = Reader::open(&file).unwrap().read(&Read { kind: Some("tool".into()), raw: true, ..Read::page(Page::End, 1) }).unwrap();
        rows.items.into_iter().next().unwrap()
    };
    let Item::Row(least) = read(0) else { panic!("the smallest frame does not fit") };
    let room = PAGE_BYTES - least.body.to_string().len() - least.raw.unwrap().len();
    let Item::Row(last) = read(room) else { panic!("the last that fits is not given whole") };
    assert_eq!(last.body["output"][0]["source"]["sha256"], sha256);
    let Item::Large { body, .. } = read(room + 1) else { panic!("one byte more fits") };
    assert!(body > data.len(), "the picture is in the body still");
}

/// What a tool is given is the harness's, whole: a tool's `input`, and a request with its
/// options, keep an object that looks like a picture (4.1). Red: an input shown changed to the
/// user who has to allow it.
#[test]
fn a_picture_in_an_input_or_a_request_stays() {
    let (data, _) = picture(5000);
    let input = json!([image(json!({"type": "base64", "media_type": "image/png", "data": data}))]);
    let mut x = using_tools(&[json!({"output": input})]);
    assert_eq!(x.rows("tool")[0].body["input"]["output"], input);
    let ask = json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": "Read", "input": {"output": input}, "tool_use_id": "toolu_0"}});
    x.line(ask.clone());
    let request = x.rows("request").pop().unwrap();
    assert_eq!(request.body["native"], ask);
}

/// A tool's kind by its name (5B.3): `Bash` a command, the file tools a file, `mcp__*` mcp, the
/// web tools web. Red: a command shown as another kind.
#[test]
fn a_tools_kind_is_read_from_its_name() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "go");
    x.begins();
    x.message_start("msg_1");
    for (i, name) in ["Bash", "Edit", "Write", "NotebookEdit", "mcp__srv__do", "WebSearch", "WebFetch", "Glob"].iter().enumerate() {
        x.line(ev(json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": format!("t{i}"), "name": name, "input": {}}})));
        x.line(assistant("msg_1", json!({"type": "tool_use", "id": format!("t{i}"), "name": name, "input": {}})));
    }
    let kinds: Vec<String> = x.rows("tool").into_iter().map(|r| r.body["tool"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kinds, ["command", "file", "file", "file", "mcp", "web", "web", "other"]);
}

/// A failed call (s6's four errors and the product case P5 on 2.1.340: an `assistant` frame with
/// `error`, then a `result` marked an error whose `errors` is null and whose `result` holds the
/// same words): the words are the result's, one shown notice; the error frame is the CLI's,
/// never the model's output, and gives nothing; the turn ends failed and the message
/// `no_output` without a named rejection. Red: the error frame
/// taken for output (`effect`); the words said twice, or not at all when only the result
/// has them; an `unusable` note for plain throttling.
#[test]
fn a_failed_call_is_no_output_and_says_why() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "hello");
    x.begins();
    x.line(json!({"type": "system", "subtype": "api_retry", "attempt": 1, "error": "rate_limit"}));
    x.line(json!({"type": "assistant", "message": {"id": "e1", "role": "assistant", "content": [{"type": "text", "text": "API Error: rate limited"}]}, "parent_tool_use_id": null, "error": "rate_limit"}));
    assert_eq!(x.r.states("p1"), vec!["begun"]);
    assert!(x.notices().is_empty(), "the frame says nothing itself");
    x.line(json!({"type": "result", "subtype": "success", "is_error": true, "errors": null, "result": "API Error: rate limited", "terminal_reason": "api_error", "usage": {}, "modelUsage": {}, "total_cost_usd": 0}));
    assert_eq!(x.r.states("p1"), vec!["begun", "not_done:no_output"]);
    assert_eq!(x.notices(), vec![json!({"text": "API Error: rate limited", "level": "error", "show": true})]);
    assert_eq!(x.turn_rows().pop().unwrap()["why"], "failed");
    assert!(x.rows("unusable").is_empty());
    assert!(x.rows("message").is_empty());
    // With no error frame before it (an error whose words only the result holds), the same.
    x.prompt("p2", "again");
    x.begins();
    x.line(json!({"type": "result", "subtype": "success", "is_error": true, "errors": null, "result": "Invalid API key", "usage": {}, "modelUsage": {}, "total_cost_usd": 0}));
    assert_eq!(x.notices().last(), Some(&json!({"text": "Invalid API key", "level": "error", "show": true})));
}

/// Excerpts of the two sign-in runs (accept-ec2.md §9). The first object is the
/// initialize reply's version and provider (none named a key). The stand-in supplied
/// the limit names, reset times and "scripted limit". The CLI supplied the error
/// classes, frame order and fields. Each replay uses its own prompt UUID.
fn failure_frames(name: &str) -> Vec<Value> {
    let mut cases: std::collections::HashMap<String, Vec<Value>> = serde_json::from_str(include_str!("__fixtures__/claude-failures.json")).unwrap();
    cases.remove(name).unwrap()
}

fn recorded(name: &str) -> (Lines, Vec<Value>) {
    let mut frames = failure_frames(name);
    let mut x = rig(launch(None, None, None));
    x.respond("initialize", frames.remove(0));
    x.prompt("p1", "first");
    x.begins();
    (x, frames)
}

fn replay(x: &mut Lines, frames: &[Value]) {
    for frame in frames {
        x.line(frame.clone());
    }
}

/// A new wording, a missing login and an expired login have the same evidence.
/// Red if a phrase or HTTP status is needed, or the mark comes after the turn ended.
#[test]
fn subscription_authentication_failed_waits_whatever_its_words() {
    for (name, words) in [
        ("api401_then_refused", None),
        ("control_no_login", None),
        ("api401_then_refused", Some("Login reached its time limit · Please run /login")),
        ("api401_then_refused", Some("different words")),
    ] {
        let (mut x, mut frames) = recorded(name);
        if let Some(words) = words {
            frames[0]["message"]["content"][0]["text"] = json!(words);
            frames[1]["result"] = json!(words);
        }
        replay(&mut x, &frames);
        assert_eq!(x.r.states("p1"), ["begun", "todo"]);
        let marks = x.rows("unusable");
        assert_eq!(marks[0].body, json!({"reason": "sign_in", "text": frames[1]["result"]}));
        assert!(marks[0].seq < x.rows("turn").last().unwrap().seq);
        assert_eq!(x.turn_rows()[0]["why"], "failed");
        assert_eq!(x.notices(), [json!({"level": "error", "show": true, "text": frames[1]["result"]})]);
    }
}

/// Red if the error class alone puts a refused API key back on the queue.
#[test]
fn api_key_authentication_failed_stays_an_ordinary_failure() {
    let frames = failure_frames("api401_then_refused");
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "first");
    x.begins();
    replay(&mut x, &frames[1..]);
    assert_eq!(x.r.states("p1"), ["begun", "not_done:no_output"]);
    assert!(x.rows("unusable").is_empty());
}

/// Red if a fixed list of limit names, an unnamed throttle, a warning, or a
/// rejection outside this turn decides the mark.
#[test]
fn only_a_named_rejection_in_this_failed_turn_counts() {
    for name in ["limit_429_unified", "limit_seven_day", "limit_xyz_week"] {
        let (mut x, frames) = recorded(name);
        replay(&mut x, &frames);
        assert_eq!(x.r.states("p1"), ["begun", "todo"], "{name}");
        assert_eq!(x.rows("unusable")[0].body, json!({"reason": "quota", "text": frames[2]["result"]}));
        assert_eq!(x.notices(), [json!({"level": "error", "show": true, "text": frames[2]["result"]})]);
    }
    for change in ["plain", "warning", "empty", "wrong error", "success", "interrupt", "stop", "previous"] {
        let (mut x, mut frames) = recorded(if change == "plain" { "limit_429_plain" } else { "limit_seven_day" });
        match change {
            "warning" => frames[0]["rate_limit_info"]["status"] = json!("allowed_warning"),
            "empty" => frames[0]["rate_limit_info"]["rateLimitType"] = json!(""),
            "wrong error" => frames[1]["error"] = json!("server_error"),
            "success" => frames[2]["is_error"] = json!(false),
            "interrupt" | "stop" => {
                x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
                if change == "interrupt" {
                    frames[2]["subtype"] = json!("error_during_execution");
                }
            }
            "previous" => {
                x.line(frames.remove(0));
                x.line(result("success", false, json!([])));
                x.prompt("p2", "again");
                x.begins();
            }
            _ => {}
        }
        replay(&mut x, &frames);
        if matches!(change, "plain" | "stop") {
            assert_eq!(x.r.states("p1"), ["begun", "not_done:no_output"], "{change}");
        }
        assert!(x.rows("unusable").is_empty(), "{change}");
    }
}

/// Red if a stop racing the ordinary error result allows the minute to resend.
#[test]
fn a_stop_holds_when_sign_in_fails_with_a_plain_result() {
    let (mut x, frames) = recorded("api401_then_refused");
    x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    assert_eq!(x.controls("interrupt").len(), 1);
    replay(&mut x, &frames);
    x.r.step(Input::Timer(Timer::Minute));
    assert_eq!(x.r.states("p1"), ["begun", "not_done:no_output"]);
    assert!(x.rows("unusable").is_empty());
    assert_eq!(x.turn_rows()[0]["why"], "failed");
    assert_eq!(x.notices().len(), 1);
}

/// Red if a missing API key alone identifies the measured sign-in.
#[test]
fn authentication_failed_requires_the_measured_provider() {
    let frames = failure_frames("control_no_login");
    for account in [json!({"apiProvider": "other"}), json!({})] {
        let mut x = rig(launch(None, None, None));
        x.respond("initialize", json!({"account": account}));
        x.prompt("p1", "first");
        x.begins();
        replay(&mut x, &frames[1..]);
        assert_eq!(x.r.states("p1"), ["begun", "not_done:no_output"]);
        assert!(x.rows("unusable").is_empty());
    }
}

/// Red if a wordless first failure silences the first notice on retry.
#[test]
fn a_wordless_failure_keeps_the_retry_notice() {
    let (mut x, frames) = recorded("api401_then_refused");
    let mut first = frames.clone();
    first[1]["result"] = json!("");
    replay(&mut x, &first);
    assert!(x.notices().is_empty());
    x.minute_after_rewind();
    x.begins();
    replay(&mut x, &frames);
    assert_eq!(x.notices(), [json!({"level": "error", "show": true, "text": frames[1]["result"]})]);
    assert_eq!(x.rows("unusable").len(), 1);
}

/// Red if a wordless quota failure leaves the previous sign-in notice in force.
#[test]
fn a_wordless_change_of_reason_allows_the_previous_notice_again() {
    let (mut x, sign_in) = recorded("api401_then_refused");
    let mut quota = failure_frames("limit_seven_day");
    quota.remove(0);
    quota[2]["result"] = json!("");
    replay(&mut x, &sign_in);
    x.minute_after_rewind();
    x.begins();
    replay(&mut x, &quota);
    let notice = json!({"level": "error", "show": true, "text": sign_in[1]["result"]});
    assert_eq!(x.notices(), [notice.clone()]);
    x.minute_after_rewind();
    x.begins();
    replay(&mut x, &sign_in);
    assert_eq!(x.notices(), [notice.clone(), notice]);
}

/// Red if each minute repeats the words, or recovery silences the next failure.
#[test]
fn one_notice_per_mark_until_model_output() {
    for name in ["api401_then_refused", "limit_seven_day"] {
        let (mut x, frames) = recorded(name);
        replay(&mut x, &frames);
        let mut retry = frames.clone();
        let result_frame = retry.iter_mut().find(|f| f["type"] == "result").unwrap();
        result_frame["result"] = json!("different words on retry");
        let raw = result_frame.to_string().into_bytes();
        for _ in 0..3 {
            x.minute_after_rewind();
            x.begins();
            replay(&mut x, &retry);
        }
        assert!(x.r.rows().iter().any(|row| row.raw.as_ref() == Some(&raw)));
        assert_eq!(x.r.states("p1"), ["begun", "todo"].repeat(4));
        assert_eq!(x.rows("unusable").len(), 1);
        let first = x.notices();
        assert_eq!(first.len(), 1);
        x.minute_after_rewind();
        x.begins();
        x.message_start("m");
        x.text_block("m", 0, "back");
        x.message_end();
        x.line(result("success", false, json!([])));
        x.prompt("p2", "next");
        x.begins();
        replay(&mut x, &frames);
        assert_eq!(x.notices(), [&first[..], &first[..]].concat());
    }
}

/// Reduced frames of the 2.1.354 plain rewind run and both versions' first
/// prompt runs. The names stand for UUIDs.
/// Substitute each new write's UUID where the CLI returned the target.
fn rewind_frames(name: &str) -> Vec<Value> {
    let mut frames: std::collections::HashMap<String, Vec<Value>> = serde_json::from_str(include_str!("__fixtures__/claude-rewind.json")).unwrap();
    frames.remove(name).unwrap()
}

fn after_answer() -> Lines {
    let (mut x, _) = recorded("api401_then_refused");
    x.message_start("message");
    x.line(ev(json!({"type":"content_block_start", "index":0})));
    replay(&mut x, &rewind_frames("answer"));
    x.r.give(vec![workriver_sidecar::testing::prompt("p2", 2, "second")]);
    x.begins();
    x
}

const REWIND: &str = "rewind_conversation";

fn rewind_reply(x: &Lines, index: usize) -> Value {
    targeted(x, index, rewind_frames("replies").remove(index))
}

fn targeted(x: &Lines, index: usize, mut reply: Value) -> Value {
    let uuid = x.uuid();
    assert_eq!(x.controls(REWIND).len(), index + 1, "expected a rewind of the unanswered prompt");
    assert_eq!(x.controls(REWIND)[index]["request"], json!({"subtype": REWIND, "target_message_uuid": uuid}));
    reply["targetMessageUuid"] = json!(uuid);
    reply["removedUserMessageUuids"][0] = json!(uuid);
    reply["firstRemovedUuids"][0] = json!(uuid);
    reply
}

/// Red if a secondary ID counts as a user,
/// a retry passes the rewind, or a reply for another request releases the write.
#[test]
fn a_failed_unanswered_prompt_is_rewound_and_checked() {
    let mut x = after_answer();
    for i in 0..2 {
        let failure = rewind_frames("failure");
        replay(&mut x, &failure[..2]);
        assert_eq!(x.turn_rows().last().unwrap()["why"], "failed");
        let reply = rewind_reply(&x, i);
        x.line(failure[2].clone());
        x.r.give(vec![workriver_sidecar::testing::prompt(&format!("later{i}"), 3 + i as i64, "later")]);
        x.line(json!({"type":"control_response","response":{"subtype":"success","request_id":"unknown","response":reply}}));
        assert_eq!(x.prompts().len(), 2 + i);
        let effects = x.respond(REWIND, reply);
        assert!(!effects.iter().any(|e| matches!(e, Effect::Log(_))));
        assert_eq!(x.prompts().len(), 3 + i);
        assert_eq!(x.prompts().last().unwrap()["message"]["content"], "second");
        x.begins();
    }
    x.message_start("back");
    x.line(ev(json!({"type":"content_block_start", "index":0})));
    replay(&mut x, &rewind_frames("failure"));
    assert_eq!(x.controls(REWIND).len(), 2);
    assert_eq!(x.r.states("p2").last().unwrap(), "effect");
}

/// Even without a block start, a non-error assistant rules out a rewind.
#[test]
fn an_unplaced_assistant_blocks_rewind_of_its_own_turn() {
    let (mut x, failure) = recorded("api401_then_refused");
    x.line(rewind_frames("answer").remove(0));
    replay(&mut x, &failure);
    assert!(x.controls(REWIND).is_empty());
    assert!(x.rows("unusable").is_empty());
}

/// An assistant in the previous turn has no bearing on this failure.
#[test]
fn an_unplaced_assistant_does_not_block_the_next_rewind() {
    let (mut x, failure) = recorded("api401_then_refused");
    x.message_start("message");
    x.text_block("message", 0, "OK");
    replay(&mut x, &rewind_frames("answer"));
    x.prompt("p2", "second");
    x.begins();
    replay(&mut x, &failure);
    rewind_reply(&x, 0);
}

/// Red if a refusal or an extra or different user lets
/// another rewind through, adds a page notice or leaves a waiting retry stuck.
#[test]
fn a_bad_rewind_reply_disables_rewind_for_this_generation() {
    for bad in ["refused", "other", "extra", "error"] {
        let mut x = after_answer();
        replay(&mut x, &rewind_frames("failure"));
        let mut reply = rewind_reply(&x, 0);
        match bad {
            "refused" => reply["rewound"] = json!(false),
            "other" => reply["removedUserMessageUuids"] = json!(["other"]),
            "extra" => reply["removedUserMessageUuids"] = json!([x.uuid(), "other"]),
            _ => {}
        }
        x.r.give(vec![workriver_sidecar::testing::prompt("later", 3, "later")]);
        let effects = if bad == "error" {
            x.line(json!({"type":"control_response","response":{"subtype":"error","request_id":x.controls(REWIND)[0]["request_id"],"error":"no"}}))
        } else {
            x.respond(REWIND, reply)
        };
        assert!(effects.iter().any(|e| matches!(e, Effect::Log(s) if s.contains("rewind"))), "{bad}");
        assert_eq!(x.prompts().len(), 3);
        x.begins();
        x.message_start("message");
        x.line(ev(json!({"type":"content_block_start", "index":0})));
        replay(&mut x, &rewind_frames("answer"));
        x.begins();
        replay(&mut x, &rewind_frames("failure"));
        assert_eq!(x.controls(REWIND).len(), 1, "{bad}");
        assert_eq!(x.notices().len(), 2);
    }
}

/// The first tick could follow the request immediately. A reply after
/// that tick releases the write and still permits the next rewind.
#[test]
fn a_rewind_reply_between_ticks_still_counts() {
    let mut x = after_answer();
    replay(&mut x, &rewind_frames("failure"));
    let reply = rewind_reply(&x, 0);
    x.r.step(Input::Timer(Timer::Minute));
    assert_eq!(x.prompts().len(), 2);
    x.respond(REWIND, reply);
    assert_eq!(x.prompts().len(), 3);
    x.begins();
    replay(&mut x, &rewind_frames("failure"));
    rewind_reply(&x, 1);
    x.r.step(Input::Timer(Timer::Minute));
    assert_eq!(x.prompts().len(), 3);
}

/// Red if a silent CLI releases the write early or holds it past the second
/// tick, whether a new message or the minute began the retry.
#[test]
fn the_minute_releases_a_retry_once_without_a_rewind_reply() {
    for arrival in [false, true] {
        let mut x = after_answer();
        replay(&mut x, &rewind_frames("failure"));
        rewind_reply(&x, 0);
        if arrival {
            x.r.give(vec![workriver_sidecar::testing::prompt("later", 3, "later")]);
        }
        assert_eq!(x.prompts().len(), 2);
        let first = x.r.step(Input::Timer(Timer::Minute));
        assert!(!first.iter().any(|e| matches!(e, Effect::Log(_))));
        assert_eq!(x.prompts().len(), 2);
        let effects = x.r.step(Input::Timer(Timer::Minute));
        assert!(effects.iter().any(|e| matches!(e, Effect::Log(s) if s.contains("rewind"))));
        assert_eq!(x.prompts().len(), 3);
        assert_eq!(x.prompts()[2]["message"]["content"], "second");
        x.begins();
        replay(&mut x, &rewind_frames("failure"));
        assert_eq!(x.controls(REWIND).len(), 1);
    }
}

/// A late reply can reveal an extra removal. Keep only the flag and count.
#[test]
fn a_late_rewind_reply_only_logs_the_count() {
    let mut x = after_answer();
    replay(&mut x, &rewind_frames("failure"));
    let mut reply = rewind_reply(&x, 0);
    reply["removedUserMessageUuids"] = json!([x.uuid(), "other"]);
    x.r.step(Input::Timer(Timer::Minute));
    x.r.step(Input::Timer(Timer::Minute));
    assert_eq!(x.prompts().len(), 3);
    let effects = x.respond(REWIND, reply);
    let logs: Vec<_> = effects.iter().filter_map(|e| match e {
        Effect::Log(s) => Some(s.as_str()),
        _ => None,
    }).collect();
    assert_eq!(logs, ["late Claude rewind reply: rewound=true, 2 user message(s) removed"]);
    assert_eq!(x.prompts().len(), 3);
    x.begins();
    replay(&mut x, &rewind_frames("failure"));
    assert_eq!(x.controls(REWIND).len(), 1);
}

/// Red if a stop of the held retry is lost, or the interrupted retry is put back.
#[test]
fn a_stop_of_the_retry_held_for_rewind_still_interrupts_it() {
    let mut x = after_answer();
    replay(&mut x, &failure_frames("limit_seven_day")[1..]);
    let reply = rewind_reply(&x, 0);
    x.r.give(vec![workriver_sidecar::testing::prompt("later", 3, "later")]);
    x.r.give(vec![workriver_sidecar::testing::stop("stop", 1, 3)]);
    x.respond(REWIND, reply);
    assert!(x.controls("interrupt").is_empty());
    x.begins();
    assert_eq!(x.controls("interrupt").len(), 1);
    replay(&mut x, &rewind_frames("failure"));
    assert_eq!(x.r.states("p2"), ["begun", "todo", "begun", "not_done:no_output"]);
    assert_eq!(x.controls(REWIND).len(), 1);
}

fn first_failure(mode: &str, frame: &Value) -> Lines {
    let mut x = rig(launch((mode == "resume").then_some("session"), None, None));
    x.respond("initialize", frame["hello"].clone());
    x.prompt("p", "first");
    x.begins();
    replay(&mut x, &rewind_frames("failure"));
    x
}

/// Both versions' first replies must remove only our prompt. Nothing
/// reported about the history before it decides the next rewind.
#[test]
fn the_first_prompt_is_rewound_on_start_and_resume() {
    for mode in ["fresh", "resume"] {
        for frame in rewind_frames(mode) {
            let mut x = first_failure(mode, &frame);
            let reply = targeted(&x, 0, frame["reply"].clone());
            assert!(!x.respond(REWIND, reply).iter().any(|e| matches!(e, Effect::Log(_))));
            x.r.step(Input::Timer(Timer::Minute));
            x.begins();
            replay(&mut x, &rewind_frames("failure"));
            let next = json!({"rewound": true, "removedUserMessageUuids": [x.uuid()]});
            assert_eq!(x.controls(REWIND).len(), 2);
            assert!(!x.respond(REWIND, next).iter().any(|e| matches!(e, Effect::Log(_))));
        }
    }
}

fn sign_in_failures_after(mut x: Lines, count: usize) {
    assert!(x.controls(REWIND).is_empty());
    x.r.give(vec![workriver_sidecar::testing::prompt("p2", 2, "second")]);
    for i in 0..count {
        assert_eq!(x.prompts().len(), 2 + i);
        x.begins();
        replay(&mut x, &rewind_frames("failure"));
        let reply = targeted(&x, i, rewind_frames("replies").remove(0));
        x.respond(REWIND, reply);
        x.r.step(Input::Timer(Timer::Minute));
    }
}

#[test]
fn sign_in_failures_are_rewound_after_an_ordinary_error() {
    let (mut x, _) = recorded("api401_then_refused");
    x.line(result("success", true, json!(["connection failed"])));
    assert_eq!(x.turn_rows()[0]["why"], "failed");
    sign_in_failures_after(x, 4);
}

#[test]
fn sign_in_failures_are_rewound_after_a_stop_before_output() {
    let (mut x, _) = recorded("api401_then_refused");
    x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    x.respond("interrupt", json!({"still_queued": []}));
    x.line(result("error_during_execution", true, json!([])));
    assert_eq!(x.turn_rows()[0]["how"], "interrupted");
    sign_in_failures_after(x, 2);
}

/// Red if the lifecycle adds a second output row for the CLI's own failure.
#[test]
fn cancelled_after_result_is_silent() {
    let (mut x, frames) = recorded("control_no_login");
    replay(&mut x, &frames);
    assert!(x.rows("other").is_empty());
    assert!(x.rows("message").is_empty());
    assert_eq!(x.notices().len(), 1);
    assert!(x.frames().contains(frames.last().unwrap()));
}

/// Red if a failure marks an effective message and suppresses reminders.
#[test]
fn a_failure_after_output_sets_no_mark_yet() {
    for name in ["api401_then_refused", "limit_seven_day"] {
        let (mut x, frames) = recorded(name);
        x.message_start("m");
        x.text_block("m", 0, "started");
        x.message_end();
        replay(&mut x, &frames);
        assert_eq!(x.r.states("p1"), ["begun", "effect"]);
        assert_eq!(x.turn_rows()[0]["why"], "failed");
        assert_eq!(x.notices().len(), 1);
        assert!(x.rows("unusable").is_empty());
    }
}

/// Red if the minute polls Claude, lets a later message pass the first,
/// clears the mark on the echo instead of the model's first block, or
/// leaves the turn that works shown as idle (4.5).
#[test]
fn only_unanswered_work_waits() {
    for name in ["api401_then_refused", "limit_xyz_week"] {
        let (mut x, frames) = recorded(name);
        x.prompt("p2", "second");
        replay(&mut x, &frames);
        assert_eq!(x.r.states("p1"), ["begun", "todo"]);
        assert_eq!(x.prompts().len(), 1);
        x.minute_after_rewind();
        assert_eq!(x.prompts()[1]["message"]["content"], "first");
        x.begins();
        assert!(x.rows("usable").is_empty());
        x.message_start("m");
        x.text_block("m", 0, "recovered");
        assert_eq!(x.rows("usable").len(), 1);
        let mut states: Vec<Value> = x.rows("state").into_iter().map(|r| r.body["state"].clone()).collect();
        states.dedup(); // The model is said in a row of its own.
        assert_eq!(states, ["idle", "working", "idle", "working"], "{name}");
        x.line(result("success", false, json!([])));
        assert_eq!(x.r.states("p1"), ["begun", "todo", "begun", "effect"]);
        assert_eq!(x.prompts()[2]["message"]["content"], "second");
    }
}

/// What a turn's items hold ends with the turn, and what cannot be named from what was shown
/// before it is the frame, whole: an `assistant` frame with no block open (after its block's
/// stop, or of another message with no stream before it); after the turn's `result`, a delta
/// and a tool's result of that turn's call. Red: a frame named by a block already closed, by
/// a turn already ended, or `:0` of nothing.
#[test]
fn a_turns_items_end_with_it() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "go");
    x.begins();
    x.message_start("msg_1");
    x.line(ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_old", "name": "Bash", "input": {}}})));
    x.line(assistant("msg_1", json!({"type": "tool_use", "id": "toolu_old", "name": "Bash", "input": {}})));
    x.line(ev(json!({"type": "content_block_stop", "index": 0})));
    let late = assistant("msg_2", json!({"type": "text", "text": "no block open"}));
    x.line(late.clone());
    x.line(result("success", false, json!(null)));
    let delta = ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "late"}}));
    x.line(delta.clone());
    x.prompt("p2", "again");
    x.begins();
    let old = json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_old", "content": "x", "is_error": false}]}, "parent_tool_use_id": null});
    x.line(old.clone());
    assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), vec![late, delta, old]);
    assert_eq!(x.rows("tool").len(), 1, "only the started row");
    assert!(x.rows("message").is_empty());
}

/// The adapters' table has `claude` (5B): it is the Claude adapter, which starts with its
/// `initialize`. Red: the name missing from the table, or another adapter behind it.
#[test]
fn the_table_has_claude() {
    let l = launch(None, None, None);
    let mut a = workriver_sidecar::adapter::make("claude", &l, &workriver_sidecar::adapter::Environment::new(Vec::new())).expect("claude is in the table");
    let mut out = workriver_sidecar::adapter::Out::default();
    a.begin(&mut out);
    let first: Value = serde_json::from_slice(&out.writes[0]).unwrap();
    assert_eq!((first["type"].as_str(), first["request"]["subtype"].as_str()), (Some("control_request"), Some("initialize")));
    assert!(args(&a.command(&l)).starts_with(&line_with(&[])));
}

// ---- requests (5B.7) --------------------------------------------------------------------

/// A `can_use_tool` as s4 showed it (2.1.340): the CLI's own id, the tool, its input and use
/// id, and the ask rule as its reason.
fn can_use(request_id: &str, tool: &str, use_id: &str, input: Value) -> Value {
    json!({"type": "control_request", "request_id": request_id, "request": {"subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": use_id, "decision_reason_type": "rule", "decision_reason_rule_source": "projectSettings"}})
}

/// The CLI's echo of our answer to `request_id` (s4: a success `control_response` carrying the
/// request's id).
fn echo_of(request_id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response}})
}

fn cancel_of(request_id: &str) -> Value {
    json!({"type": "control_cancel_request", "request_id": request_id})
}

/// S8's questions: one single choice, one multi-select.
fn questions() -> Value {
    json!([
        {"question": "Q1 colour?", "header": "Colour", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}], "multiSelect": false},
        {"question": "Q2 which parts?", "header": "Parts", "options": [{"label": "A", "description": "first"}, {"label": "B", "description": "second"}], "multiSelect": true}
    ])
}

impl Lines {
    /// Up, a message begun, its turn started, one message streaming a tool use of `tool`
    /// (s4's order: the block's start, its frame, its stop, then the request).
    fn using(&mut self, use_id: &str, tool: &str, input: Value) {
        self.up();
        self.prompt("m1", "go");
        self.begins();
        self.message_start("msg_1");
        self.line(ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": use_id, "name": tool, "input": {}}})));
        self.line(assistant("msg_1", json!({"type": "tool_use", "id": use_id, "name": tool, "input": input})));
        self.line(ev(json!({"type": "content_block_stop", "index": 0})));
        self.message_end();
    }

    fn requests(&mut self) -> Vec<Value> {
        self.rows("request").into_iter().map(|r| r.body).collect()
    }

    fn settled(&mut self) -> Vec<(u64, String)> {
        self.rows("settled").into_iter().map(|r| (r.body["request"].as_u64().unwrap(), r.body["how"].as_str().unwrap().to_owned())).collect()
    }

    fn seq(&mut self, n: usize) -> u64 {
        self.requests()[n]["request"].as_u64().unwrap()
    }

    fn answer(&mut self, entry: &str, request: u64, option: &str) {
        self.r.give(vec![workriver_sidecar::testing::answer(entry, 1, request, option)]);
    }

    fn answer_form(&mut self, entry: &str, request: u64, answer: Value) {
        self.r.give(vec![workriver_sidecar::testing::given(entry, "answer", json!({"answer": {"generation": 1, "request": request, "answer": answer}}), 300, 0)]);
    }

    /// The control responses written (our answers and refusals), in order.
    fn replies(&self) -> Vec<Value> {
        self.writes().into_iter().filter(|v| v["type"] == "control_response").collect()
    }

    fn state(&self, id: &str) -> String {
        self.r.states(id).pop().unwrap_or_default()
    }

    fn last_state(&mut self) -> String {
        self.rows("state").into_iter().filter_map(|r| r.body["state"].as_str().map(str::to_owned)).next_back().unwrap_or_default()
    }
}

/// An ask rule's request (s4) is a request of kind `tool` the CLI waits on: its tool use's
/// item and turn, the command as its summary, the rule as its reason, the frame whole, and
/// workriver's three options. Accept is a success reply carrying the input as it came; the core
/// settles it at the write done (no reply to come); the CLI's echo then moves nothing. Red: no
/// request; options other than the three; the input not given back; the answer settled at its
/// mark or left to the echo; the echo an `other` row; a directory the frame does not name.
#[test]
fn an_approval_is_a_tool_request_and_its_accept_a_reply() {
    let mut x = rig(launch(None, None, None));
    let input = json!({"command": "echo ask-me > a1.txt", "description": "Write a file"});
    x.using("toolu_k1", "Bash", input.clone());
    let frame = can_use("r-1", "Bash", "toolu_k1", input.clone());
    x.line(frame.clone());
    let req = x.requests().pop().expect("a request");
    assert_eq!((req["kind"].as_str(), req["item"].as_str(), req["summary"].as_str(), req["why_kind"].as_str()), (Some("tool"), Some("msg_1:0"), Some("echo ask-me > a1.txt"), Some("rule")));
    // The frame names no directory, so the request says none (never the agent's own).
    assert_eq!(req["cwd"], Value::Null, "{req}");
    let ids: Vec<&str> = req["options"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["accept", "decline", "cancel"]);
    assert!(req["form"].is_null());
    assert_eq!(req["native"], frame);
    assert_eq!(x.last_state(), "blocked");
    let seq = x.seq(0);
    x.answer("a1", seq, "accept");
    assert_eq!(x.replies(), [echo_of("r-1", json!({"behavior": "allow", "updatedInput": input}))]);
    assert_eq!(x.state("a1"), "begun");
    assert!(x.settled().is_empty());
    x.r.wrote("a1");
    assert_eq!(x.state("a1"), "effect");
    assert_eq!(x.settled(), [(seq, "answered".to_owned())]);
    assert_eq!(x.last_state(), "working");
    x.line(echo_of("r-1", json!({"behavior": "allow", "updatedInput": input})));
    assert_eq!(x.settled().len(), 1);
    assert_eq!(x.r.states("a1").iter().filter(|s| *s == "effect").count(), 1);
    assert!(x.rows("other").is_empty(), "the echo is read, not an unknown frame");
}

/// Decline and cancel (s4): a deny with the manager's sentence for the model, and cancel the
/// same with `interrupt`; neither carries the input. A Write's summary is its file. The turn a
/// cancel ends is interrupted, not failed. Red: a payload rebuilt with the input; an empty
/// message; cancel without `interrupt`; its turn's end taken for a failure.
#[test]
fn decline_and_cancel_are_denials_and_cancel_interrupts() {
    for (option, want) in [
        ("decline", json!({"behavior": "deny", "message": "The user declined this action."})),
        ("cancel", json!({"behavior": "deny", "message": "The user declined this action.", "interrupt": true})),
    ] {
        let mut x = rig(launch(None, None, None));
        let input = json!({"file_path": "/work/w.txt", "content": "written\n"});
        x.using("toolu_k5", "Write", input.clone());
        x.line(can_use("r-5", "Write", "toolu_k5", input));
        assert_eq!(x.requests()[0]["summary"], "/work/w.txt");
        let seq = x.seq(0);
        x.answer("a", seq, option);
        assert_eq!(x.replies(), [echo_of("r-5", want)], "{option}");
        x.r.wrote("a");
        // s4: a decline lets the turn complete; cancel ends it `error_during_execution`, which
        // is the stop the user chose.
        let (subtype, how) = if option == "cancel" { ("error_during_execution", "interrupted") } else { ("success", "finished") };
        x.line(json!({"type": "result", "subtype": subtype, "is_error": option == "cancel", "result": "", "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0}));
        let end = x.turn_rows().pop().unwrap();
        assert_eq!((end["how"].as_str(), end.get("why")), (Some(how), None), "{option}");
    }
}

/// A question (s4, s8): a request of kind `question` with the flat form, each question by its
/// position, a typed answer allowed, `multi` from `multiSelect`; no options. The answer is an
/// allow carrying the questions as they came and the answers by question text, several joined
/// by ", " (s8 took "A, B"), a typed text as it is. Red: an id of Claude's own taken, `multi`
/// lost, the questions not given back, the answers keyed by position.
/// The fake harness's `ask_tool` (`testing::asks`, which the page's end-to-end tests raise)
/// writes the rows this adapter writes of the frames of the test above: the tool use's row,
/// then its request. Red: a field the fake's rows lack, add, or word otherwise.
#[test]
fn the_fake_harness_asks_as_this_adapter_writes() {
    let rows = |rows: Vec<Row>| -> Vec<(String, Value)> {
        rows.into_iter()
            .filter(|r| r.kind == "tool" || r.kind == "request")
            .map(|mut r| {
                r.body.as_object_mut().unwrap().remove("request");
                (r.kind, r.body)
            })
            .collect()
    };
    let tool = json!({"command": "echo ask-me > a1.txt", "description": "Write a file"});
    for (word, name, call, input) in [("tool", "Bash", "toolu_k1", tool), ("choose", "AskUserQuestion", "toolu_q", json!({"questions": questions()}))] {
        let mut x = rig(launch(None, None, None));
        x.using(call, name, input.clone());
        x.line(can_use("r-1", name, call, input));
        x.flush();
        let mut fake = Rig::new(1);
        fake.up();
        for line in workriver_sidecar::testing::asks(word, 1, "t1") {
            fake.harness(line);
        }
        fake.step(Input::Timer(Timer::Flush));
        let ours = rows(x.r.rows());
        assert_eq!(ours.len(), 2, "{word}");
        assert_eq!(rows(fake.rows()), ours, "{word}");
    }
}

#[test]
fn a_question_is_a_form_and_its_answers_go_back_by_text() {
    let mut x = rig(launch(None, None, None));
    let input = json!({"questions": questions()});
    x.using("toolu_q", "AskUserQuestion", input.clone());
    let mut frame = can_use("r-q", "AskUserQuestion", "toolu_q", input);
    frame["request"]["requires_user_interaction"] = json!(true);
    x.line(frame);
    let req = x.requests().pop().unwrap();
    assert_eq!(req["kind"], "question");
    assert!(req["options"].is_null());
    assert_eq!(req["summary"], "Q1 colour? / Q2 which parts?");
    assert_eq!(req["form"], json!({"questions": [
        {"id": "1", "header": "Colour", "text": "Q1 colour?", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}], "other": true, "multi": false},
        {"id": "2", "header": "Parts", "text": "Q2 which parts?", "options": [{"label": "A", "description": "first"}, {"label": "B", "description": "second"}], "other": true, "multi": true}
    ]}));
    assert_eq!(x.last_state(), "blocked");
    let seq = x.seq(0);
    x.answer_form("aq", seq, json!({"1": ["my own words"], "2": ["A", "B"]}));
    assert_eq!(x.replies(), [echo_of("r-q", json!({"behavior": "allow", "updatedInput": {"questions": questions(), "answers": {"Q1 colour?": "my own words", "Q2 which parts?": "A, B"}}}))]);
    x.r.wrote("aq");
    assert_eq!(x.settled(), [(seq, "answered".to_owned())]);
}

/// A question's answer that does not read as one (not an object of lists of texts, or a
/// question left out) is `not_done`, `cannot_read`: nothing is written, the sidecar goes on,
/// and the question stays open for an answer that reads. Red: the sidecar ends on it.
#[test]
fn a_question_s_answer_that_does_not_read_is_cannot_read() {
    let mut x = rig(launch(None, None, None));
    let input = json!({"questions": questions()});
    x.using("toolu_q", "AskUserQuestion", input.clone());
    x.line(can_use("r-q", "AskUserQuestion", "toolu_q", input));
    let seq = x.seq(0);
    for (n, bad) in [json!("A"), json!({"1": "Red", "2": ["A"]}), json!({"1": ["Red"], "2": [1]}), json!({"1": ["Red"]})].into_iter().enumerate() {
        let id = format!("bad{n}");
        x.answer_form(&id, seq, bad.clone());
        assert_eq!(x.r.states(&id), ["not_done:cannot_read"], "{bad}");
    }
    assert!(x.replies().is_empty(), "{:?}", x.replies());
    x.answer_form("aq", seq, json!({"1": ["Red"], "2": ["A"]}));
    assert_eq!(x.replies().len(), 1);
}

/// `control_cancel_request` (s5, s8) is the CLI's word that the request is over: with no answer
/// begun the request is `withdrawn` and a later answer `request_ended`, nothing written; with an
/// answer begun and its write not yet done, the answer is `effect` and the request `answered`,
/// once (5.5, row 5). Red: a cancellation that names nothing; an answer written to a withdrawn
/// request.
#[test]
fn a_cancellation_ends_the_request() {
    let mut x = rig(launch(None, None, None));
    x.using("toolu_k1", "Bash", json!({"command": "echo ask-me"}));
    x.line(can_use("r-1", "Bash", "toolu_k1", json!({"command": "echo ask-me"})));
    let seq = x.seq(0);
    x.line(cancel_of("r-1"));
    assert_eq!(x.settled(), [(seq, "withdrawn".to_owned())]);
    x.answer("late", seq, "accept");
    assert_eq!(x.r.states("late"), ["not_done:request_ended"]);
    assert!(x.replies().is_empty());

    let mut x = rig(launch(None, None, None));
    x.using("toolu_k1", "Bash", json!({"command": "echo ask-me"}));
    x.line(can_use("r-1", "Bash", "toolu_k1", json!({"command": "echo ask-me"})));
    let seq = x.seq(0);
    x.answer("a", seq, "accept");
    x.line(cancel_of("r-1"));
    assert_eq!(x.state("a"), "effect");
    x.r.wrote("a");
    assert_eq!(x.settled(), [(seq, "answered".to_owned())]);
    assert_eq!(x.r.states("a").iter().filter(|s| *s == "effect").count(), 1);
}

/// A question left open at a stop (s8): the interrupt is written, the CLI cancels the question
/// (`withdrawn`), and the turn ends `error_during_execution`, interrupted. Red: the question
/// settled by the turn's end, or left open after the cancellation.
#[test]
fn a_question_open_at_a_stop_is_withdrawn() {
    let mut x = rig(launch(None, None, None));
    let input = json!({"questions": [questions()[0].clone()]});
    x.using("toolu_q1", "AskUserQuestion", input.clone());
    x.line(can_use("r-q1", "AskUserQuestion", "toolu_q1", input));
    let seq = x.seq(0);
    x.r.give(vec![workriver_sidecar::testing::stop("s1", 1, 1)]);
    assert_eq!(x.controls("interrupt").len(), 1);
    x.line(cancel_of("r-q1"));
    assert_eq!(x.settled(), [(seq, "withdrawn".to_owned())]);
    x.line(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0}));
    assert_eq!(x.turn_rows().pop().unwrap()["how"], "interrupted");
    assert_eq!(x.last_state(), "idle");
}

/// Any other `control_request` is refused at once (s12: an MCP server's form, `elicitation`, so
/// refused reached its server as a cancel and the turn completed): an error reply naming it,
/// the frame an `other` row, a shown notice; no request, the agent not `blocked`. A
/// `can_use_tool` the schema's fields do not read in gets the measured refusal of a tool, a deny
/// (s4: not run, the turn goes on), with the same row and notice. One with no string
/// `request_id` cannot be answered: its frame, and nothing written. Red: a request opened for
/// it; no reply (the CLI would wait); the error reply at a tool's gate; the notice hidden.
#[test]
fn another_request_is_refused_at_once() {
    let mut x = rig(launch(None, None, None));
    x.using("toolu_m", "mcp__forms__ask", json!({}));
    let form = json!({"type": "control_request", "request_id": "e-1", "request": {"subtype": "elicitation", "mcp_server_name": "forms", "message": "Pick a colour.", "mode": "form", "property_order": ["colour"], "requested_schema": {"type": "object", "properties": {"colour": {"type": "string", "enum": ["red", "blue"]}}}}});
    x.line(form.clone());
    let bad = json!({"type": "control_request", "request_id": "r-bad", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "toolu_m"}});
    x.line(bad.clone());
    let unnamed = json!({"type": "control_request", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {}, "tool_use_id": "toolu_m"}});
    x.line(unnamed.clone());
    assert_eq!(x.replies(), [
        json!({"type": "control_response", "response": {"subtype": "error", "request_id": "e-1", "error": "workriver: not supported"}}),
        echo_of("r-bad", json!({"behavior": "deny", "message": "workriver: not supported"})),
    ]);
    assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), vec![form, bad, unnamed]);
    let notices = x.notices();
    assert_eq!(notices.len(), 2);
    assert!(notices.iter().all(|n| n["show"] == true && n["level"] == "warning"));
    assert!(notices[0]["text"].as_str().unwrap().ends_with("elicitation"));
    assert!(x.requests().is_empty());
    assert_ne!(x.last_state(), "blocked");
}

/// `system/permission_denied` (sa; the schema's `SDKPermissionDeniedMessage`) is a shown warning
/// in Claude's words: the tool and its reason, else the message the model got; no request.
/// Red: the denial hidden, or opened as a card.
#[test]
fn a_denial_is_a_shown_notice() {
    let mut x = rig(launch(None, None, None));
    x.using("toolu_a0", "Bash", json!({"command": "git push --force origin main"}));
    x.line(json!({"type": "system", "subtype": "permission_denied", "tool_name": "Bash", "tool_use_id": "toolu_a0", "decision_reason_type": "classifier", "decision_reason": "Classifier unavailable", "message": "Not run.", "uuid": "u", "session_id": "s"}));
    x.line(json!({"type": "system", "subtype": "permission_denied", "tool_name": "Bash", "tool_use_id": "toolu_a1", "message": "Not run.", "uuid": "u", "session_id": "s"}));
    let notices = x.notices();
    assert_eq!(notices.iter().map(|n| n["text"].as_str().unwrap()).collect::<Vec<_>>(), ["Bash: Classifier unavailable", "Bash: Not run."]);
    assert!(notices.iter().all(|n| n["show"] == true && n["level"] == "warning"));
    assert!(x.requests().is_empty());
    assert!(x.rows("other").is_empty());
}

/// A question form Claude's own shapes cannot carry does not decode, and gets a tool's measured
/// refusal (s4: a deny), before any card: questions not one to four, a question of fewer than two
/// options (the schema's `@minItems`, `@maxItems`), and two questions of one text, since the answers
/// go back keyed by text (`AskUserQuestionOutput`). Red: a card that would lose an answer or
/// that the schema excludes; the error reply at a tool's gate.
#[test]
fn a_question_claude_cannot_carry_is_denied_before_a_card() {
    let one = questions()[0].clone();
    let mut single = one.clone();
    single["options"] = json!([one["options"][0]]);
    let mut same = questions()[1].clone();
    same["question"] = one["question"].clone();
    let five: Vec<Value> = (1..=5).map(|n| { let mut q = one.clone(); q["question"] = json!(format!("Q{n}?")); q }).collect();
    for (name, qs) in [("no question", json!([])), ("five questions", json!(five)), ("one option", json!([single])), ("two of one text", json!([one, same]))] {
        let mut x = rig(launch(None, None, None));
        let input = json!({"questions": qs});
        x.using("toolu_q", "AskUserQuestion", input.clone());
        let frame = can_use("r-q", "AskUserQuestion", "toolu_q", input);
        x.line(frame.clone());
        assert!(x.requests().is_empty(), "{name}");
        assert_eq!(x.replies(), [echo_of("r-q", json!({"behavior": "deny", "message": "workriver: not supported"}))], "{name}");
        assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), vec![frame], "{name}");
        assert_eq!(x.notices().len(), 1, "{name}");
        assert_ne!(x.last_state(), "blocked", "{name}");
    }
}

/// Only what was measured ends a request: the success echo of our answer (s4) or the CLI's
/// cancel (s5, s8). An error `control_response` naming an open request is its frame, an `other`
/// row; the request stays open and is answered as before. Red: the card closed as withdrawn.
#[test]
fn an_error_response_ends_no_request() {
    let mut x = rig(launch(None, None, None));
    x.using("toolu_k1", "Bash", json!({"command": "echo ask-me"}));
    x.line(can_use("r-1", "Bash", "toolu_k1", json!({"command": "echo ask-me"})));
    let seq = x.seq(0);
    let error = json!({"type": "control_response", "response": {"subtype": "error", "request_id": "r-1", "error": "no"}});
    x.line(error.clone());
    assert!(x.settled().is_empty());
    assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), vec![error]);
    x.answer("a", seq, "accept");
    x.r.wrote("a");
    assert_eq!(x.settled(), [(seq, "answered".to_owned())]);
}

/// A question in the shape serde's derive also reads, positional arrays in place of objects:
/// the answer is built from the questions as decoded, so no text of the harness reaches a
/// panic; one well-formed reply, the questions given back as they came. Red: the sidecar
/// panics when the answer is written.
#[test]
fn a_question_read_in_by_position_is_answered_without_a_panic() {
    let mut x = rig(launch(None, None, None));
    let questions = json!([["Q1 colour?", "Colour", [["Red", "warm"], ["Blue", "cold"]], false]]);
    let input = json!({"questions": questions});
    x.using("toolu_p", "AskUserQuestion", input.clone());
    x.line(can_use("r-p", "AskUserQuestion", "toolu_p", input));
    let seq = x.seq(0);
    x.answer_form("ap", seq, json!({"1": ["Red"]}));
    assert_eq!(x.replies(), [echo_of("r-p", json!({"behavior": "allow", "updatedInput": {"questions": questions, "answers": {"Q1 colour?": "Red"}}}))]);
}
