//! The Claude adapter and the real core, a step at a time, fed lines written here (sidecar.md
//! 5B, the kind "Lines", as `tests/codex.rs` for Codex). Each line is in a shape a checked
//! point of `tests/claude_real.rs` showed of 2.1.340 (5A.3, the row named in the case's doc),
//! or the vendor's schema where the doc says so. **A Lines case is evidence of the adapter's
//! rule, never of Claude**. Each case's doc says the break in the adapter that turns it red.

use std::ffi::OsString;
use std::path::Path;

use serde_json::{Value, json};
use workriver_sidecar::adapter::claude::Claude;
use workriver_sidecar::adapter::{Adapter, Command};
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::{FRAME, Row};
use workriver_sidecar::launch::{Guide, Launch};
use workriver_sidecar::protocol::FromDaemon;
use workriver_sidecar::testing::Rig;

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

fn line_with(more: &[&str]) -> Vec<String> {
    LINE.iter().chain(more).map(|s| s.to_string()).collect()
}

// ---- the session ------------------------------------------------------------------------

/// The command (5A.3 rows 1, 2, 17). A start: the line, the model, the guide's text, and
/// `--session-id` of a UUID the adapter made; a resume: the line, the model and `--resume`
/// alone (a guide given with a resume is sent nowhere; `--session-id` with `--resume` is
/// refused). Nothing is removed from the environment (f4). Red: a resume given the guide or a
/// session id; a session id that is no UUID; a mode other than `auto`.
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
    assert_eq!(args(&Claude::new(&l).command(&l)), line_with(&["--resume", "s-old"]));
}

/// "Up" at the handshake's answer, before any input (5A.3 row 2): the session given on the
/// command line, the version, the model the launch names resolved by the handshake's `models`
/// (none named: `default`'s; one no entry names: as given), the guide's hash for a new session;
/// a resume is up on its session with no guide. Red: up taken from `system/init`; a model
/// guessed for an unknown name; a resumed session given a guide.
#[test]
fn up_at_the_handshake_with_the_session_the_version_and_the_model() {
    for (model, runs) in [(None, "claude-opus-5-5"), (Some("sonnet"), "claude-sonnet-5-5"), (Some("claude-sonnet-5-5[1m]"), "claude-sonnet-5-5[1m]")] {
        let l = launch(None, model, Some(guide("g1")));
        let mut x = rig(l.clone());
        assert_eq!(x.controls("initialize").len(), 1);
        x.up();
        let launch = &x.rows("launch")[0].body;
        assert_eq!((launch["resumed"].as_bool(), launch["guide"].as_str(), launch["version"].as_str(), launch["model"].as_str()), (Some(false), Some("g1"), Some(VERSION), Some(runs)), "{model:?}");
        assert!(uuid::Uuid::parse_str(launch["session"].as_str().unwrap()).is_ok());
    }
    let mut x = rig(launch(Some("s-old"), None, Some(guide("g1"))));
    x.up();
    let launch = &x.rows("launch")[0].body;
    assert_eq!((launch["session"].as_str(), launch["resumed"].as_bool()), (Some("s-old"), Some(true)));
    assert!(launch.get("guide").is_none());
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
}

/// What the adapter does not know is an `other` row, whole; a line that is not JSON is one too,
/// and so is a frame no case showed (`rate_limit_event`), a lifecycle of a state not shown, and
/// a frame of a turn when none of ours is open. A known frame read for nothing (`system/init`,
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
    let r = result("success", false, json!(null));
    x.line(r.clone());
    assert!(x.rows("turn").is_empty());
    assert!(x.frames().contains(&r));
}

/// A `result` is read by the fields the vendor's schema requires of its subtype (`subtype`,
/// `is_error`, `usage`, `modelUsage`, `total_cost_usd`; `result` of a success, `errors` of an
/// error): one without them (`is_error` missing, or not a boolean), or of a subtype no case
/// showed, is an `other` row and ends nothing; the turn's genuine `result` after it ends it.
/// Red: a frame of `type: "result"` alone ending the turn as completed; an
/// `error_during_execution` with no boolean `is_error` ending it as failed.
#[test]
fn a_result_that_does_not_decode_ends_nothing() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.prompt("p1", "hello");
    x.begins();
    let bare = json!({"type": "result"});
    let unshown = json!({"type": "result", "subtype": "error_max_turns", "is_error": true, "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0});
    let no_flag = json!({"type": "result", "subtype": "error_during_execution", "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0});
    let text_flag = json!({"type": "result", "subtype": "error_during_execution", "is_error": "true", "errors": [], "usage": {}, "modelUsage": {}, "total_cost_usd": 0});
    let frames = [bare, unshown, no_flag, text_flag];
    for f in &frames {
        x.line(f.clone());
    }
    assert!(x.turn_rows().is_empty());
    assert_eq!(x.rows("other").into_iter().map(|r| r.body["native"].clone()).collect::<Vec<_>>(), frames);
    x.line(result("success", false, json!(null)));
    assert_eq!(x.turn_rows().pop().unwrap()["how"], "finished");
}

/// `compact_boundary` is a compaction (5A.3 row 15, s13). Red: it kept as a frame only.
#[test]
fn a_compact_boundary_is_a_compaction() {
    let mut x = rig(launch(None, None, None));
    x.up();
    x.line(json!({"type": "system", "subtype": "compact_boundary", "compact_metadata": {"trigger": "manual"}}));
    assert_eq!(x.rows("compacted").len(), 1);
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
    assert!(deltas.iter().all(|r| r.raw.is_none()), "a delta keeps no frame");
    assert!(!x.frames().iter().any(|f| f["event"]["type"] == "content_block_delta"));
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
/// `no_output`; nothing is "cannot be used now" (the user's decision). Red: the error frame
/// taken for output (`effect`); the words said twice, or not at all when only the result
/// has them; an `unusable` note for Claude.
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
    assert_eq!(args(&a.command(&l))[..LINE.len()], line_with(&[])[..]);
}
