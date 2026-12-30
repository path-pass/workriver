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
        "first":first,"guide":"expected","manager_output":[
            {"kind":"launch","generation":1,"body":{"guide":"expected","session":"s","resumed":false}},
            {"kind":"tool","body":{"phase":"started","tool":"command","item":"cmd","input":"workriver chat post --intent i --to teamlead --text 'Merge now'"}},
            {"kind":"tool","body":{"phase":"completed","tool":"command","item":"cmd","exit":0,"output":"message reply to teamlead\n"}}],
        "projects":[{"id":"p"}],"repositories":[{"id":"r","project":"p"}],
        "intent":{"id":"i","project":"p","state":"done"},
        "team":{"lead":"lead","state":"finished","handoff":"h"},
        "lines":[{"id":"l","repository":"r","branch":"feat/blue","base":"main","state":"closed"}],
        "tasks":[
            {"id":"t","kind":"implement","line":"l","agent":"writer","state":"delivered","evidence":[{"result":sha}]},
            {"id":"v","kind":"review","agent":"reader","state":"delivered","reviews":"t","reviewed_sha":sha,"findings":[{"state":"deferred"}]},
            {"id":"g","kind":"gate","state":"answered","result":"done","answers":[{"id":"a","task":"g","result":"done","progress":"confirmed"}]}],
        "merge_requests":[{"id":"q","line":"l","repository":"r","branch":"feat/blue","head_sha":sha,
            "result":{"request_sha":sha,"outcome":{"merged":{"sha":sha}}}}],
        "messages":[
            {"id":"root","author":{"kind":"user"},"recipient":"manager","place":{"channel":{"kind":"project","id":"p"},"root":null}},
            {"record":{"kind":"intent","id":"i"},"recipient":"teamlead","pos":1},
            {"record":{"kind":"gate_answered","id":"g"},"pos":2},
            {"record":{"kind":"merge_request","id":"q"},"recipient":"manager","pos":3},
            {"id":"reply","delivery":{"agent":"lead","word":"took_effect"},"place":{"channel":{"kind":"intent","id":"i"}},"author":{"agent":"mgr"},"recipient":"teamlead","text":"Merge now","pos":4},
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
    scene.manager_output(&records, rows(&records, "manager_output")?, records["guide"].as_str().unwrap())?;
    scene.controls(&records, "a")
}

#[test]
fn review_reports_all_three_failures_without_a_review_task_or_gate() {
    let tmp = tempfile::tempdir().unwrap();
    let scene = Scene {
        root: tmp.path(),
        first: "first",
        project: "p",
        repo: "r",
        manager: "mgr",
        post: "root",
    };
    let mut r = json!({
        "lines":[{"id":"l","repository":"r","branch":"feat/blue","base":"main"}],
        "tasks":[{"id":"t","kind":"implement","line":"l","agent":"writer","state":"delivered","evidence":[{}]}],
        "team":{"lead":"lead"},
        "agents":[{"id":"mgr","role":"manager"},{"id":"lead","role":"teamlead"},{"id":"writer","role":"worker"}]
    });
    let why = scene.reviewed(&r).unwrap_err();
    assert_eq!(why, "missing review; missing gate; unexpected tasks");

    for agent in r["agents"].as_array_mut().unwrap() {
        agent["harness"] = json!("claude");
        agent["runs_model"] = json!("expected");
        agent["runs_version"] = json!("1");
    }
    r["tasks"][0]["agent"] = Value::Null;
    r["tasks"][0]["state"] = json!("todo");
    r["tasks"][0]["evidence"] = json!([]);
    let why = scene.before_gate(&r, "claude", "expected").unwrap_err();
    assert_eq!(why, concat!(
        "missing review; missing gate; implementation and evidence; unexpected tasks; ",
        "role assignment: implement; unexpected team"
    ));

    r["agents"][2]["id"] = json!("reader");
    r["tasks"].as_array_mut().unwrap().push(json!({
        "id":"v","kind":"review","reviews":"t","agent":"reader","state":"todo","findings":[],"reviewed_sha":null
    }));
    let why = scene.before_gate(&r, "claude", "expected").unwrap_err();
    assert_eq!(why, concat!(
        "missing gate; implementation and evidence; independent review; unexpected tasks; ",
        "role assignment: implement; reviewed commit; unexpected team"
    ));

    r["agents"].as_array_mut().unwrap().push(json!({"id":"writer","role":"worker"}));
    let why = scene.before_gate(&r, "claude", "expected").unwrap_err();
    assert!(why.starts_with("INVALID launch or model") && why.contains("missing gate"), "{why}");

    r["tasks"][0]["state"] = json!("delivered");
    r["tasks"][0]["evidence"] = Value::Null;
    let why = scene.reviewed(&r).unwrap_err();
    assert!(why.starts_with("INVALID missing evidence") && why.contains("missing gate"), "{why}");

    r["tasks"][0]["state"] = json!("todo");
    let why = scene.reviewed(&r).unwrap_err();
    assert!(why.starts_with("INVALID missing evidence") && why.contains("implementation and evidence"), "{why}");
}

#[test]
fn review_reports_both_the_wrong_commit_and_its_wrong_contents() {
    let why = rehearsal(true, |r| r["tasks"][1]["reviewed_sha"] = r["first"].clone()).unwrap_err();
    assert_eq!(why, "reviewed commit; reviewed contents");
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
        json!({"state":"blocked"}),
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
fn a_failed_start_ends_the_wait_with_its_reason() {
    // As the service gives it: a kind and its values.
    let why = json!({"kind":"harness_cannot_run","agent":"manager","machine":"here","harness":"codex"});
    let list = |a: Value| json!({"items":[{"role":"worker","intent":"i","start_error":why.clone()}, a]});
    let manager = |state: &str, why: Value| list(json!({"role":"manager","intent":null,"state":state,"generation":1,"runs_version":"1","start_error":why}));
    let e = up(&manager("stopped", why.clone()), "manager").unwrap_err();
    assert!(e.starts_with("INVALID manager: ") && e.contains("harness_cannot_run") && e.contains("codex"), "{e}");
    assert_eq!(up(&manager("starting", Value::Null), "manager"), Ok(None));
    assert_eq!(up(&manager("idle", Value::Null), "manager").unwrap().unwrap()["state"], "idle");
    let team = |why: Value| json!({"state":"failed","fail_reason":why});
    assert!(reason(&team(why.clone())["fail_reason"]).unwrap().contains("harness_cannot_run"));
    assert_eq!(reason(&team(Value::Null)["fail_reason"]), None);
    assert_eq!(reason(&json!({})["fail_reason"]), None);
}

// The shape of a real run: the manager started a to-do, which made intent "i1", added "i2"
// for the same work, and abandoned "i2" before it was ever delegated. Every intent has a
// teamlead row from its making; i2's was never started.
fn a_stray_draft() -> (Vec<Value>, Vec<Value>) {
    let intents = vec![
        json!({"id":"i1","state":"delegated","machine":"m"}),
        json!({"id":"i2","state":"abandoned","machine":null}),
    ];
    let ran = |id: &str, role: &str, intent: Value| json!({
        "id":id,"role":role,"intent":intent,"state":"idle","generation":1,
        "harness":"claude","runs_model":"expected","runs_version":"1"
    });
    let agents = vec![
        ran("manager", "manager", Value::Null),
        ran("lead", "teamlead", json!("i1")),
        ran("writer", "worker", json!("i1")),
        ran("reader", "worker", json!("i1")),
        json!({"id":"lead2","role":"teamlead","intent":"i2","state":"closed","generation":0,
            "harness":null,"runs_model":null,"runs_version":null}),
    ];
    (intents, agents)
}

#[test]
fn an_intent_given_up_before_it_was_delegated_is_not_the_paths() {
    let (intents, agents) = a_stray_draft();
    let (intent, set_aside) = path_intent(&intents).unwrap();
    assert_eq!((&intent["id"], set_aside.as_slice()), (&json!("i1"), &["i2"][..]));
    let team = path_agents(agents, &set_aside);
    assert_eq!(team.iter().map(|a| a["id"].as_str().unwrap()).collect::<Vec<_>>(), ["manager", "lead", "writer", "reader"]);
    models(&team, "claude", "expected").unwrap();
}

#[test]
fn a_second_intent_that_was_delegated_or_a_set_aside_lead_that_ran_still_fails() {
    let (intents, agents) = a_stray_draft();
    for (state, machine) in [("abandoned", json!("m")), ("delegated", json!("m")), ("draft", Value::Null), ("done", json!("m"))] {
        let mut intents = intents.clone();
        intents[1]["state"] = json!(state);
        intents[1]["machine"] = machine;
        assert_eq!(path_intent(&intents).unwrap_err(), "expected one intent, got 2", "{state}");
    }
    let mut only = intents.clone();
    only[0] = only[1].clone();
    only[0]["id"] = json!("i0");
    assert_eq!(path_intent(&only).unwrap_err(), "expected one intent, got 0");
    let mut started = agents.clone();
    started[4]["generation"] = json!(1);
    assert_eq!(models(&path_agents(started, &["i2"]), "claude", "expected").unwrap_err(), "unexpected team");
    let mut worker = agents.clone();
    worker[4]["role"] = json!("worker");
    assert_eq!(models(&path_agents(worker, &["i2"]), "claude", "expected").unwrap_err(), "unexpected team");
    // A worker of the intent set aside that did start: only the unstarted lead is left out.
    let mut extra = agents;
    let mut stray = extra[2].clone();
    stray["id"] = json!("writer2");
    stray["intent"] = json!("i2");
    extra.push(stray);
    let team = path_agents(extra, &["i2"]);
    assert_eq!(team.iter().map(|a| a["id"].as_str().unwrap()).collect::<Vec<_>>(), ["manager", "lead", "writer", "reader", "writer2"]);
    assert_eq!(models(&team, "claude", "expected").unwrap_err(), "unexpected team");
}

#[test]
fn check_the_model_the_harness_reports() {
    let mut team: Vec<_> = ["worker", "teamlead", "worker", "manager"].into_iter()
        .map(|role| json!({"role":role,"harness":"claude","runs_model":"expected","model":null,"runs_version":"1"}))
        .collect();
    let judge = |team: &[Value]| models(team, "claude", "expected");
    assert!(judge(&team).is_ok());
    team.push(team[0].clone());
    assert_eq!(judge(&team).unwrap_err(), "unexpected team");
    team.pop();
    for role in ["manager", "unknown"] {
        team[0]["role"] = json!(role);
        assert_eq!(judge(&team).unwrap_err(), "unexpected team");
    }
    team[0]["role"] = json!("worker");
    for field in ["runs_model", "harness", "runs_version"] {
        let mut wrong = team.clone();
        wrong[0][field] = json!("another");
        assert_eq!(judge(&wrong).unwrap_err(), "INVALID launch or model");
    }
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

#[test]
fn a_card_requires_the_whole_command_and_one_delivered_answer_of_ours() {
    let card = json!({"id":"c","kind":"tool","state":"pending","agent":"a","generation":1,"request":7,"summary":"workriver brief","answers":[]});
    let request = json!({"approval":"c","generation":1,"seq":7,"body":{"native":{"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"workriver brief"}}}}});
    let live = Default::default();
    let why = answer_issued::<()>(&live, "c", &card, &request, || panic!("posted a live answer")).unwrap_err();
    assert_eq!(why, "unverified approval c");
    let dry = std::sync::Mutex::new(vec!["workriver brief".to_owned()]);
    assert_eq!(answer_issued(&dry, "c", &card, &request, || Ok(42)), Ok(42));
    assert!(dry.into_inner().unwrap().is_empty());
    let mut forged = request.clone();
    forged["body"]["native"]["request"]["input"]["command"] = json!("workriver brief && echo unrelated");
    let dry = std::sync::Mutex::new(vec!["workriver brief".to_owned()]);
    let why = answer_issued::<()>(&dry, "c", &card, &forged, || panic!("answered a forged request")).unwrap_err();
    assert_eq!(why, "INVALID approval does not match the requested action");
    assert!(check_request(&card, &request, "git status").is_err());
    let mut answered = card.clone();
    answered["answers"] = json!([{"id":"receipt","option":"accept","delivery":{"state":"effect"}}]);
    assert!(check_request(&answered, &request, "workriver brief").is_err());
    answered["state"] = json!("settled");
    answered["settled_how"] = json!("answered");
    // As the service answers it (`workriver`'s own test reads a real page with these functions).
    let page = |records: Value| json!({"messages":[{"record":{"kind":"approval","id":"c"}},{"record":null},{"record":{"kind":"task","id":"t"}}],"records":records});
    let mut messages = messages_of(&mut page(json!({"approvals":{"c":answered.clone()},"tasks":{}}))).unwrap();
    assert_eq!(messages.len(), 3);
    let receipts = std::collections::HashMap::from([("c".to_string(), "receipt".to_string())]);
    assert!(approval_receipts(&messages, &receipts).is_ok());
    assert!(approval_receipts(&messages, &Default::default()).is_err());
    assert!(approval_receipts(&[], &receipts).is_err());
    // A card whose approval the answer does not have; an answer of another receipt; no page.
    for records in [json!({"approvals":{}}), json!({"approvals":{"d":answered}}), Value::Null] {
        assert_eq!(approval_receipts(&messages_of(&mut page(records)).unwrap(), &receipts).unwrap_err(), "INVALID missing approval");
    }
    assert!(approval_receipts(&messages, &std::collections::HashMap::from([("c".into(), "another".into())])).is_err());
    assert!(messages_of(&mut json!({})).is_none());
    let answers = &mut messages[0]["record"]["approval"]["answers"];
    answers[0]["delivery"]["state"] = json!("not_done");
    assert!(approval_receipts(&messages, &receipts).is_err());
    messages[0]["record"]["approval"]["answers"] =
        json!([{"id":"receipt","option":"accept","delivery":{"state":"effect"}},{"id":"other"}]);
    assert!(approval_receipts(&messages, &receipts).is_err());
}

#[test]
fn a_failed_team_closes_the_manager_then_lead_then_workers_even_after_an_error() {
    let agents = vec![
        json!({"role":"worker","id":"w","state":"blocked"}),
        json!({"role":"teamlead","id":"l","state":"idle"}),
        json!({"role":"manager","id":"m","state":"idle"}),
        json!({"role":"worker","id":"ended","state":"closed"}),
    ];
    let mut closed = vec![];
    let result = close_team(agents, |id| {
        closed.push(id.to_owned());
        if id == "l" { Err("close refused".into()) } else { Ok(()) }
    });
    assert_eq!(closed, ["m", "l", "w"]);
    assert_eq!(result.unwrap_err(), "close refused");
}

#[test]
fn only_a_failed_command_reports_its_refusal() {
    let reason = "refused: T1: an approval of the team's agents is pending";
    let mut row = json!({"kind":"tool","body":{"tool":"command","phase":"completed","error":true,
        "output":format!("Exit code 1\n{reason}")}});
    assert_eq!(tool_refusal(&row), Some(reason));
    row["body"]["error"] = json!(false);
    assert_eq!(tool_refusal(&row), None);
    row["body"]["exit"] = json!(1);
    row["body"]["output"] = json!("refused (403)");
    assert_eq!(tool_refusal(&row), Some("refused (403)"));
    row["body"]["output"] = json!("unrelated error");
    assert_eq!(tool_refusal(&row), None);
}

#[test]
fn the_first_launch_must_use_the_product_guide() {
    for (key, broken) in [
        ("/manager_output/0/body/guide", json!("other")),
        ("/manager_output/0/generation", json!(2)),
        ("/manager_output/0/body/resumed", json!(true)),
        ("/manager_output/0/body/session", Value::Null),
    ] {
        assert_eq!(rehearsal(true, |r| *r.pointer_mut(key).unwrap() = broken).unwrap_err(), "INVALID manager launch");
    }
}

fn send_merge_reply(r: &mut Value, to: &str) {
    r["messages"][4]["recipient"] = json!(to);
    r["manager_output"][1]["body"]["input"] = json!(format!("workriver chat post --intent i --to {to} --text 'Merge now'"));
    r["manager_output"][2]["body"]["output"] = json!(format!("message reply to {to}\n"));
}

#[test]
fn merge_reply_can_name_this_teams_lead() {
    rehearsal(true, |r| send_merge_reply(r, "agent:lead")).unwrap();
}

#[test]
fn merge_reply_to_another_agent_does_not_count() {
    let error = rehearsal(true, |r| send_merge_reply(r, "agent:writer")).unwrap_err();
    assert_eq!(error, "manager reply between request and merge");
}

#[test]
fn merge_reply_receipt_names_the_recorded_recipient() {
    assert_eq!(rehearsal(true, |r| {
        r["messages"][4]["recipient"] = json!("agent:lead");
    }).unwrap_err(), "merge reply receipt");
}

#[test]
fn the_opening_and_notices_can_name_only_the_agent_in_that_role() {
    for (index, to, why) in [
        (0, "agent:mgr", "INVALID user messages"),
        (1, "agent:lead", "missing intent notice"),
        (3, "agent:mgr", "missing merge_request notice"),
        (6, "agent:mgr", "missing intent notice"),
    ] {
        rehearsal(true, |r| r["messages"][index]["recipient"] = json!(to)).unwrap();
        let error = rehearsal(true, |r| r["messages"][index]["recipient"] = json!("agent:writer")).unwrap_err();
        assert!(error.starts_with(why), "{error}");
    }
}

#[test]
fn merge_reply_requires_the_manager_and_the_correct_order() {
    for (condition, swap) in [
        ("manager author", None),
        ("delegation before answer", Some([1, 2])),
        ("answer before request", Some([2, 3])),
        ("request before reply", Some([3, 4])),
        ("reply before result", Some([4, 5])),
        ("result before closure", Some([5, 6])),
    ] {
        let result = rehearsal(true, |r| {
            let messages = r["messages"].as_array_mut().unwrap();
            if let Some(pair) = swap {
                let [a, b] = messages.get_disjoint_mut(pair).unwrap();
                std::mem::swap(&mut a["pos"], &mut b["pos"]);
            } else {
                messages[4]["author"]["agent"] = json!("writer");
            }
        });
        assert_eq!(result, Err("manager reply between request and merge".into()), "{condition}");
    }
}

#[test]
fn merge_reply_must_match_the_commands_receipt() {
    assert_eq!(rehearsal(true, |r| {
        r["manager_output"][2]["body"]["output"] = json!("message another to teamlead");
    }).unwrap_err(), "merge reply receipt");
}

#[test]
fn merge_reply_must_reach_this_lead() {
    assert_eq!(rehearsal(true, |r| {
        send_merge_reply(r, "agent:lead");
        r["messages"][4]["delivery"]["agent"] = json!("writer");
    }).unwrap_err(), "merge reply delivery");
    assert_eq!(rehearsal(true, |r| {
        r["messages"][4]["delivery"]["word"] = json!("did_not_take_effect");
    }).unwrap_err(), "merge reply delivery");
}
