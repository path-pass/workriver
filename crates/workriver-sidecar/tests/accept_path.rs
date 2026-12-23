//! Offline controls for one completed team's receipts.
#[path = "accept/path_verdict.rs"]
mod path_verdict;
use path_verdict::*;
use serde_json::{Value, json};
use std::path::Path;

fn git(base: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(base)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn rehearsal(push: bool, change: impl FnOnce(&mut Value)) -> Result<(), String> {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    git(root, &["init", "-q", "--bare", "-b", "main", "origin"]);
    git(root, &["clone", "-q", "origin", "notes"]);
    let base = root.join("notes");
    let commit = |text: &str| {
        std::fs::write(base.join("notes.txt"), text).unwrap();
        git(&base, &["add", "notes.txt"]);
        git(
            &base,
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "-qm",
                "notes",
            ],
        );
        git(&base, &["rev-parse", "HEAD"])
    };
    let first = commit("red\n");
    git(&base, &["push", "origin", "main"]);
    git(&base, &["switch", "-c", "feat/blue"]);
    let sha = commit("red\nblue\n");
    git(&base, &["switch", "main"]);
    git(&base, &["merge", "--ff-only", "feat/blue"]);
    if push {
        git(&base, &["push", "origin", "main"]);
    }
    let mut records = json!({
        "projects":[{"id":"p"}],"repositories":[{"id":"r","project":"p"}],
        "intent":{"id":"i","project":"p","state":"done"},
        "team":{"lead":"lead","state":"finished","handoff":"h"},
        "lines":[{"id":"l","repository":"r","branch":"feat/blue","base":"main","state":"closed"}],
        "tasks":[
            {"id":"t","kind":"implement","line":"l","agent":"writer","state":"delivered","evidence":[{"result":sha}]},
            {"id":"v","kind":"review","agent":"reader","state":"delivered","reviews":"t","reviewed_sha":sha,"findings":[{"state":"deferred"}]},
            {"id":"g","kind":"gate","state":"answered","result":"pass","answers":[{"id":"a","task":"g","result":"pass","progress":"confirmed"}]}],
        "merge_requests":[{"id":"q","line":"l","repository":"r","branch":"feat/blue","head_sha":sha,
            "result":{"request_sha":sha,"outcome":{"merged":{"sha":sha}}}}],
        "messages":[
            {"id":"root","author":{"kind":"user"},"recipient":"manager","place":{"channel":{"kind":"project","id":"p"},"root":null}},
            {"record":{"kind":"intent","id":"i"},"recipient":"teamlead","pos":1},
            {"record":{"kind":"gate_answered","id":"g"},"pos":2},
            {"record":{"kind":"merge_request","id":"q"},"recipient":"manager","pos":3},
            {"place":{"channel":{"kind":"intent","id":"i"}},"author":{"agent":"mgr"},"recipient":"teamlead","text":"Merge now","pos":4},
            {"record":{"kind":"merge_result","id":"q"},"pos":5},
            {"record":{"kind":"intent","id":"i"},"recipient":"manager","text":"The team is closed: the intent can be done.","pos":6},
            {"author":{"agent":"mgr"},"recipient":"human","place":{"channel":{"kind":"project","id":"p"},"root":"root"},"text":sha}],
        "agents":[{"id":"mgr","role":"manager","state":"idle"},{"id":"lead","role":"teamlead","state":"closed"},
            {"id":"writer","role":"worker","state":"closed"},{"id":"reader","role":"worker","state":"closed"}]
    });
    change(&mut records);
    let scene = Scene {
        root,
        first: &first,
        project: "p",
        repo: "r",
        manager: "mgr",
        post: "root",
    };
    scene.finish(&records, "a")?;
    scene.controls(&records, "a")
}

#[test]
fn deferred_feedback_allows_the_reviewed_commit() {
    rehearsal(true, |_| {}).unwrap();
}

#[test]
fn another_reviewed_commit() {
    assert_eq!(
        rehearsal(true, |v| v["tasks"][1]["reviewed_sha"] = json!("a".repeat(40))).unwrap_err(),
        "reviewed commit"
    );
}

#[test]
fn merge_without_push() {
    assert_eq!(rehearsal(false, |_| {}).unwrap_err(), "remote main");
}

#[test]
fn reply_elsewhere() {
    assert_eq!(
        rehearsal(true, |v| v["messages"][7]["place"]["root"] = json!("wrong")).unwrap_err(),
        "reply in opening thread"
    );
}

#[test]
fn extra_user_record_or_replaced_answer() {
    for (key, row) in [
        ("projects", json!({"id":"other"})),
        ("repositories", json!({"id":"other"})),
        ("messages", json!({"id":"other","author":{"kind":"user"}})),
        ("answer", json!({"id":"other"})),
    ] {
        let why = rehearsal(true, |v| {
            if key == "answer" {
                v["tasks"][2]["answers"][0] = row
            } else {
                v[key].as_array_mut().unwrap().push(row)
            }
        })
        .unwrap_err();
        assert!(why.starts_with("INVALID") && why.contains("other"), "{why}");
    }
}

#[test]
fn unresolved_feedback_or_a_fix_blocks_the_gate() {
    for row in [json!({"state":"open"}), json!({"state":"accepted","fix_task":"fix"})] {
        assert_eq!(
            rehearsal(true, |v| v["tasks"][1]["findings"][0] = row).unwrap_err(),
            "review needs a decision or a fix"
        );
    }
}

#[test]
fn only_idle_members_with_no_deliveries_end_a_model_step() {
    let idle = json!({"state":"idle","situation":{"row":"idle"},"waits":{"held":null,"waiting":0}});
    assert!(settled(std::slice::from_ref(&idle)).unwrap());
    for patch in [
        json!({"state":"working"}),
        json!({"waits":{"held":{"message":"m"},"waiting":0}}),
        json!({"waits":{"held":null,"waiting":1}}),
        json!({"situation":{"row":"closing"}}),
    ] {
        let mut a = idle.clone();
        a.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        assert!(!settled(&[idle.clone(), a]).unwrap());
    }
    assert!(settled(&[json!({"state":"stopped","start_error":"launch failed"})]).is_err());
}

#[test]
fn check_the_model_the_harness_reports() {
    let a = json!({"harness":"claude","runs_model":"expected","model":null,"runs_version":"1"});
    assert!(models(&[a.clone(), a.clone(), a.clone(), a.clone()], "claude", "expected").is_ok());
    let mut other = a.clone();
    other["runs_model"] = json!("another");
    assert!(models(&[a.clone(), a.clone(), a, other], "claude", "expected").is_err());
}

#[test]
fn a_different_channel_is_not_the_required_handover() {
    assert_eq!(
        rehearsal(true, |v| {
            v["messages"][4]["place"] = json!({"channel":{"kind":"project","id":"p"}});
        })
        .unwrap_err(),
        "manager reply between request and merge"
    );
}

#[test]
fn only_the_product_transitions_have_deadlines() {
    let m = json!({"id":"m","role":"manager","state":"idle","situation":{"row":"idle"},"waits":{"held":null,"waiting":0}});
    let mut lead = m.clone();
    lead["id"] = json!("l");
    lead["role"] = json!("teamlead");
    let mut r = json!({"intent":{"state":"draft"},"tasks":[]});
    let one = std::slice::from_ref(&m);
    assert_eq!(pending(one, &r).unwrap(), None);
    r["intent"]["state"] = json!("delegated");
    assert_eq!(pending(one, &r).unwrap().unwrap().seconds(), Some(123));
    r["team"] = json!({"state":"working","lead":"l"});
    let mut live = vec![m.clone(), lead];
    live[1]["situation"]["row"] = json!("starting");
    assert_eq!(pending(&live, &r).unwrap().unwrap().seconds(), Some(123));
    live[1]["situation"]["row"] = json!("working");
    assert_eq!(pending(&live, &r).unwrap().unwrap().seconds(), None);
    live[1]["situation"]["row"] = json!("idle");
    assert_eq!(pending(&live, &r).unwrap(), None);
    r["tasks"] = json!([{"id":"v","state":"delivered"},{"kind":"gate","state":"todo","after":["v"]}]);
    assert_eq!(pending(&live, &r).unwrap().unwrap().seconds(), None);
    r["tasks"][0]["state"] = json!("dropped");
    assert_eq!(pending(&live, &r).unwrap(), None);
    r["team"]["state"] = json!("finished");
    assert_eq!(pending(&live, &r).unwrap().unwrap().seconds(), Some(8));
    live[1]["situation"]["row"] = json!("closing");
    assert_eq!(pending(&live, &r).unwrap().unwrap().seconds(), Some(8));
    assert_eq!(pending(one, &r).unwrap(), None);
    assert!(pending(&live[1..], &r).is_err());
}
