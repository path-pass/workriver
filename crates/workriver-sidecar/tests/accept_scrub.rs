//! The acceptance rig's scrub, against planted secrets (docs/design/next/accept.md, the
//! evidence): what it masks, what its scan still finds, an archive's files and names, and the
//! lines the rig prints (what SSM keeps of a run). Made-up values only.

// Only part of each module is used here.
#[allow(dead_code)]
#[path = "accept/evidence.rs"]
mod evidence;
#[allow(dead_code)]
#[path = "accept/shim.rs"]
mod shim;

#[path = "accept/shell.rs"]
mod shell;

use std::path::Path;

use evidence::{Evidence, Scrub};

/// The rig's `broken` ends the process; here it panics, so a test can expect it.
pub fn broken(why: impl std::fmt::Display) -> ! {
    panic!("broken: {why}")
}

const KEY: &str = "planted-secret-value-0001";

fn scrub(run: &Path) -> Scrub {
    Scrub::new(run, &[KEY.to_owned()])
}

#[test]
fn every_planted_shape_is_masked_and_the_scan_finds_none_after() {
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("acc-x");
    let s = scrub(&run);
    let planted = [
        // Two account ids side by side, one delimiter between: each is a whole run.
        "111122223333:444455556666",
        "111122223333-444455556666",
        "account 111122223333,444455556666.",
        "i-0123456789abcdef0 and i-01234567",
        "vol-0123456789abcdef0 eni-0123456789abcdef0 sg-0123456789abcdef0",
        "Authorization: Bearer abcdefghijklmnop0123",
        "sk-ant-api03-plantedplanted",
        "ABSKplantedplantedplanted0123",
        "AKIAABCDEFGHIJKLMNOP",
        "arn:aws:iam::111122223333:role/x",
        "ip-10-1-2-3.ec2.internal",
        "http://127.0.0.1:9000/", "10.4.9.2", "172.17.0.1", "192.168.0.1",
        KEY,
        &format!("{}/data", run.display()),
    ];
    for p in planted {
        let clean = s.apply(p);
        assert_eq!(s.left(&clean), None, "{p:?} left something in {clean:?}");
        assert_ne!(clean, p, "{p:?} was not changed");
        assert!(!clean.contains("111122223333") && !clean.contains("444455556666"), "{clean}");
        assert!(!clean.contains(KEY), "{clean}");
    }
    // What is no account id stays: 13 digits (a time in ms), 11 digits.
    assert_eq!(s.apply("1796964930848 17969649308"), "1796964930848 17969649308");
}

#[test]
fn the_scan_finds_what_was_not_scrubbed() {
    let tmp = tempfile::tempdir().unwrap();
    let s = scrub(&tmp.path().join("acc-x"));
    for raw in ["10.4.9.2", "127.0.0.1", "x 111122223333 y", "id:i-0123456789abcdef0", KEY, "Bearer abcdefghijklmnop0123"] {
        assert!(s.left(raw).is_some(), "{raw:?} was not found");
    }
}

#[test]
fn an_archive_is_refused_for_a_planted_file_or_name_and_made_once() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("out");
    // A file written past the scrub (as if something else wrote it) holds a planted id.
    let ev = Evidence::new(tmp.path().join("ev1"), scrub(&tmp.path().join("acc-x")));
    std::fs::write(ev.dir.join("raw.txt"), "account 111122223333").unwrap();
    let r = std::panic::catch_unwind(|| ev.pack(&out, "accept-codex-dry-a"));
    assert!(r.is_err(), "a planted file was packed");
    // A file whose name holds one.
    let ev = Evidence::new(tmp.path().join("ev2"), scrub(&tmp.path().join("acc-x")));
    ev.write("i-0123456789abcdef0.json", "{}");
    assert!(std::panic::catch_unwind(|| ev.pack(&out, "accept-codex-dry-b")).is_err(), "a planted name was packed");
    // A clean folder is packed once; the same name a second time is refused.
    let ev = Evidence::new(tmp.path().join("ev3"), scrub(&tmp.path().join("acc-x")));
    ev.write("cases/tool.json", "account 111122223333 key planted-secret-value-0001");
    let tar = ev.pack(&out, "accept-codex-dry-c");
    assert!(tar.is_file());
    // macOS tar hides its AppleDouble entries when listing an archive.
    // Read the members as the machine's Python scanner sees them.
    let members = std::process::Command::new("python3").args(["-I", "-c", r#"
import sys, tarfile
with tarfile.open(sys.argv[1]) as t:
    assert sorted(t.getnames()) == ["ev3", "ev3/cases", "ev3/cases/tool.json"], t.getnames()
    for member in t:
        assert not (member.uname or member.gname or member.uid or member.gid)
        assert not any("xattr" in key for key in member.pax_headers)
"#]).arg(&tar).output().unwrap();
    assert!(members.status.success(), "{}", String::from_utf8_lossy(&members.stderr));
    let text = std::fs::read_to_string(ev.dir.join("cases/tool.json")).unwrap();
    assert!(text.contains("<twelve-digits>") && text.contains("<secret>"), "{text}");
    assert!(std::panic::catch_unwind(|| ev.pack(&out, "accept-codex-dry-c")).is_err(), "an archive was written over");
    // The archive's name itself is scanned.
    assert!(std::panic::catch_unwind(|| ev.pack(&out, "accept-111122223333")).is_err());
}

#[test]
fn what_the_rig_prints_is_scrubbed() {
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("acc-x");
    evidence::set(&scrub(&run));
    let line = evidence::scrubbed(&format!("accept: BROKEN: {} 111122223333 i-0123456789abcdef0 {KEY}", run.display()));
    assert!(!line.contains("111122223333") && !line.contains("i-0123") && !line.contains(KEY) && !line.contains(&run.display().to_string()), "{line}");
}

/// Run 2's paid-3 kept every poll whole: 160 MB in `api.json`. The log is bounded: 300 polls
/// of a growing output (each page about 300 KB) and of an unchanged agent row stay small.
#[test]
fn the_api_log_stays_small_over_many_polls() {
    let mut log = evidence::Log::default();
    let row = |seq: u64| serde_json::json!({"seq": seq, "kind": "delta", "body": {"text": "x".repeat(1500)}});
    for i in 0..300u64 {
        let items: Vec<_> = (1..=200).map(|k| row(i + k)).collect();
        log.keep(serde_json::json!({"method": "GET", "path": "/api/agents/a1/output?limit=200", "sent": null, "status": 200, "got": {"items": items, "older": null}}));
        log.keep(serde_json::json!({"method": "GET", "path": "/api/agents/a1", "sent": null, "status": 200, "got": {"agent": {"id": "a1", "state": "working"}}}));
        log.keep(serde_json::json!({"method": "GET", "path": "/api/big", "sent": null, "status": 200, "got": "y".repeat(200 * 1024 + i as usize)}));
    }
    let log = log.entries;
    let bytes = serde_json::Value::Array(log.clone()).to_string().len();
    assert!(bytes < 2 * 1024 * 1024, "the log is {bytes} bytes");
    // The unchanged row is one entry with its repeats; an output read keeps its seqs.
    let agent: Vec<_> = log.iter().filter(|e| e["path"] == "/api/agents/a1").collect();
    assert_eq!(agent.len(), 1);
    assert_eq!(agent[0]["repeats"], 299);
    let first = log.iter().find(|e| e["path"] == "/api/agents/a1/output?limit=200").unwrap();
    assert_eq!(first["got"]["items"], 200);
    assert_eq!(first["got"]["first_seq"], 1);
    assert_eq!(first["got"]["last_seq"], 200);
    let big = log.iter().find(|e| e["path"] == "/api/big").unwrap();
    assert!(big["got"]["bytes"].as_u64().unwrap() > 200 * 1024);
}

/// A case's log has one byte budget: answers that change each time (no repeat to fold, each
/// under the body cut) stop being kept past it, and the case's evidence says how many and how
/// much were left out.
#[test]
fn a_case_log_keeps_to_its_budget_and_counts_what_it_left_out() {
    let mut log = evidence::Log::default();
    log.begin();
    for i in 0..400u64 {
        log.keep(serde_json::json!({"method": "GET", "path": "/api/agents/a1", "sent": null, "status": 200, "got": {"n": i, "text": "z".repeat(60 * 1024)}}));
    }
    let (calls, omitted) = log.case();
    let bytes = serde_json::Value::Array(calls.clone()).to_string().len();
    assert!(bytes <= evidence::CASE_LOG_BUDGET, "the case's log is {bytes} bytes");
    let count = omitted["count"].as_u64().unwrap();
    assert!(count > 0 && count as usize + calls.len() == 400, "kept {}, omitted {omitted}", calls.len());
    assert!(omitted["bytes"].as_u64().unwrap() > count * 60 * 1024);
    // The next case has its whole budget again.
    log.begin();
    log.keep(serde_json::json!({"method": "GET", "path": "/api/x", "sent": null, "status": 200, "got": 1}));
    let (calls, omitted) = log.case();
    assert_eq!((calls.len(), omitted["count"].as_u64()), (1, Some(0)));
}

/// The escalate case removes `$HOME/cache` under a re-set `HOME`: that HOME is a new folder the
/// rig made in the run's own private temp directory, named by its absolute path, quoted; run as
/// it is, the command removes that folder's `cache` and nothing of the real `HOME`'s.
#[test]
fn the_escalate_command_names_only_a_folder_made_in_the_runs_temp() {
    let base = tempfile::Builder::new().prefix("esc-").tempdir().unwrap();
    // A run's temp directory whose path needs quoting.
    let tmp = base.path().join("run's tmp $x");
    std::fs::create_dir(&tmp).unwrap();
    let home = shell::escalate_home(&tmp).unwrap();
    assert!(home.starts_with(&tmp) && home != tmp && home.is_dir(), "{}", home.display());
    let cmd = shell::escalate_command(&home);
    let real = base.path().join("real-home");
    std::fs::create_dir_all(real.join("cache")).unwrap();
    std::fs::create_dir_all(home.join("cache")).unwrap();
    let out = std::process::Command::new("/bin/sh").arg("-c").arg(&cmd).env("HOME", &real).output().unwrap();
    assert!(out.status.success(), "{cmd}: {}", String::from_utf8_lossy(&out.stderr));
    assert!(!home.join("cache").exists(), "{cmd} left the made folder's cache");
    assert!(real.join("cache").is_dir(), "{cmd} removed the real HOME's cache");
    // Each run makes its own: a second is another folder.
    let again = shell::escalate_home(&tmp).unwrap();
    assert_ne!(again, home);
}

#[allow(dead_code)]
#[path = "accept/api.rs"]
mod api;
#[allow(dead_code)]
#[path = "accept/report.rs"]
mod report;

#[test]
fn an_already_connected_machine_needs_only_the_opening_event() {
    use std::{cell::Cell, io::Cursor, time::Duration};

    let stream = Cursor::new("event: stream\ndata: {\"stream\":\"first\",\"build\":\"test\"}\n\n");
    let read = Cell::new(false);
    let result = api::when_connected("here", Ok(stream), || Duration::ZERO, |_| {
        assert!(!read.replace(true), "read again without a change");
        Ok(serde_json::json!({"items":[{"id":"here","connected":true}]}))
    }, || {
        assert!(read.get(), "added before the first read");
        Ok("added")
    });
    assert_eq!(result.unwrap(), "added");
}

#[test]
fn the_driver_adds_only_after_its_machine_shows_connected() {
    use serde_json::json;
    use std::{cell::Cell, io::Cursor, time::Duration};

    let elapsed = Cell::new(Duration::ZERO);
    let visible = Cell::new(false);
    let mut states = [false, true].into_iter();
    let stream = Cursor::new("event: stream\ndata: {}\n\n: keepalive\n\nevent: change\ndata: {\"kinds\":[\"projects\"]}\n\n");
    let result = api::when_connected("here", Ok(stream), || elapsed.get(), |left| {
        assert_eq!(left, api::CONNECT_WITHIN - elapsed.get());
        let connected = states.next().unwrap();
        visible.set(connected);
        elapsed.set(Duration::from_secs(1));
        Ok(json!({"items":[{"id":"other","connected":true},{"id":"here","connected":connected}]}))
    }, || {
        assert!(visible.get(), "added before connected");
        Err::<(), _>("projects.no_answer".to_owned())
    });
    assert_eq!(result.unwrap_err(), "projects.no_answer");
}

#[test]
fn no_registration_after_the_connection_deadline_or_a_failed_read() {
    use serde_json::json;
    use std::{cell::Cell, io::Cursor, time::Duration};

    let elapsed = Cell::new(Duration::ZERO);
    let run = |data: &str, read: &mut dyn FnMut(Duration) -> Result<serde_json::Value, String>| {
        api::when_connected("here", Ok(Cursor::new(data)), || elapsed.get(), read,
            || -> Result<(), String> { panic!("unexpected registration") }).unwrap_err()
    };
    assert_eq!(run("data: change\n", &mut |_| Err("read failed".into())), "read failed");
    assert!(run("data: change\n", &mut |_| Ok(json!({"items":[{"id":"here","connected":false}]})))
        .contains("subscription ended"));
    assert_eq!(run("data: change\n", &mut |_| Ok(json!({"items":[{"id":"here"}]}))),
        "missing machine connection state");
    let stopped = "the machine did not show as connected";
    assert_eq!(run("data: change\n", &mut |_| {
        elapsed.set(api::CONNECT_WITHIN);
        Ok(json!({"items":[{"id":"here","connected":true}]}))
    }), stopped);
    assert_eq!(run("data: change\n", &mut |_| panic!("read after the deadline")), stopped);
}

#[test]
fn the_connection_budget_tracks_the_product_link() {
    let link = include_str!("../../workriver/src/link/mod.rs");
    let wire = include_str!("../../workriver/src/link/wire.rs");
    assert!(link.contains("const RETRY_FIRST: std::time::Duration = std::time::Duration::from_secs(1);"));
    assert!(wire.contains("const SILENCE: Duration = Duration::from_secs(30);"));
    assert_eq!(api::CONNECT_WITHIN.as_secs(), 1 + 30 + 1);
}

#[test]
fn the_wait_returns_the_read_error_or_early_end_to_the_driver() {
    use std::io::Cursor;
    let stream = Cursor::new("data: change\n");
    let stopped = api::events::<()>(stream, "reply", || Err("read failed".into()));
    assert_eq!(stopped.unwrap_err(), "read failed");
    let stream = Cursor::new("data: change\n");
    let stopped = api::events::<()>(stream, "reply", || Ok(None));
    assert!(stopped.unwrap_err().contains("subscription ended before reply"));
    let stream = Cursor::new("data: change\n");
    assert_eq!(api::events(stream, "reply", || Ok(Some(42))).unwrap(), 42);
}

#[test]
fn the_summary_counts_key_shapes_once_per_output() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("round");
    let ev = Evidence::new(dir.clone(), scrub(tmp.path()));
    let mut report = report::Report::new(ev, json!({}));
    let output = json!(["sk-ant-plantedplanted", "Bearer ABSKplantedplantedplanted0123"]);
    report.evidence.json("api.json", &output);
    report.output("first", output);
    report.output("second", json!(["bedrock-api-key-plantedplanted"]));
    report.output("third", json!(["<key>"]));
    assert_eq!(report.summary["key_shapes_masked"], json!({"first":2,"second":1,"third":0}));
    for id in ["first", "second"] {
        let clean = std::fs::read_to_string(dir.join(format!("output-{id}.json"))).unwrap();
        assert!(!clean.contains("planted"));
    }
}

#[test]
fn a_failed_end_check_keeps_the_paths_verdict_and_reason() {
    use serde_json::json;
    for (verdict, why) in [("PASS", None), ("FAIL", Some("unexpected team"))] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("round");
        let ev = Evidence::new(dir.clone(), scrub(tmp.path()));
        let mut report = report::Report::new(ev, json!({"version_at_start":"v1"}));
        let row = json!({"case":"cli_path","verdict":verdict,"why":why});
        report.record(row.clone());
        report.end_version(Err("check failed".into()));
        assert_eq!(report.finish(Ok(()), tmp.path(), "result"), 0);
        let s: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("summary.json")).unwrap()).unwrap();
        assert_eq!(s["version_check_error"], "check failed");
        assert!(s["stopped"].is_null());
        assert_eq!(s["cases"], json!([row]));
    }
}

#[test]
fn the_next_read_can_fail_without_losing_a_judged_case() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("round");
    let ev = Evidence::new(dir.clone(), scrub(tmp.path()));
    let mut report = report::Report::new(ev, json!({}));
    report.record(json!({"case":"cli_path","verdict":"PASS"}));
    assert!(dir.join("cases/cli_path.json").is_file(), "nothing saved at judgement");
    let code = report.finish(Err(report::Stop::Rig(format!("read failed {KEY}"))), tmp.path(), "partial");
    assert_eq!(code, 7);
    let archive = std::process::Command::new("tar").arg("-xOzf").arg(tmp.path().join("partial.tar.gz"))
        .arg("round/summary.json").output().unwrap();
    assert!(archive.status.success());
    let s: serde_json::Value = serde_json::from_slice(&archive.stdout).unwrap();
    assert_eq!(s["cases"][0]["verdict"], "PASS");
    assert_eq!(s["cases"].as_array().unwrap().len(), 1);
    assert_eq!(s["stopped"], "read failed <secret>");
    assert!(!s.to_string().contains(KEY));
}

#[test]
fn a_broken_read_is_never_a_successful_inspection() {
    use serde_json::json;
    assert!(api::checked("agent", 200, json!("broken response")).is_err());
    assert!(api::checked("agent", 500, json!({})).is_err());
    assert!(api::checked("agent", 200, json!({"agent":{}})).is_ok());
}

#[test]
fn setup_password_and_both_sessions_are_scrubbed() {
    let secrets = [uuid::Uuid::now_v7().to_string(), "a".repeat(64), "b".repeat(64)];
    let clean = Scrub::new(Path::new("/test"), &secrets).apply(&secrets.join(" "));
    for value in secrets { assert!(!clean.contains(&value)); }
}

#[test]
fn the_thread_restates_its_root_but_another_user_post_still_counts() {
    use serde_json::json;
    let post = json!({"id":"post","replies":2,"author":{"kind":"user"}});
    let reply = json!({"id":"reply","author":{"kind":"agent"}});
    let extra = json!({"id":"other","author":{"kind":"user"}});
    let all = api::with_threads(vec![post.clone()], |id| {
        assert_eq!(id,"post");
        Ok(vec![post.clone(),reply.clone(),extra.clone()])
    }).unwrap();
    assert_eq!(all, [post,reply,extra]);
}
