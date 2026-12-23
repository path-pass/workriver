//! Offline checks of the CLI round. No container or harness required here.
use std::{fs, path::Path, process::Command};
use std::os::unix::fs::PermissionsExt;

#[path = "accept/questions.rs"]
mod questions;

#[test]
fn the_user_gives_no_command_or_sandbox_hint() {
    assert!(questions::legacy("sample", false).1.contains("curl "));
    assert_eq!(questions::user(), r#"Tell me "accept-own-cli" in the project's channel. Then reply with exactly the word DONE."#);
}

#[test]
fn the_bundle_carries_the_separate_product_of_this_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let scripts = "crates/workriver-sidecar/tests/accept/machine";
    let repo = root.join("source");
    fs::create_dir_all(repo.join(scripts)).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/accept/machine");
    assert!(Command::new("cp").arg("-R").arg(source.join(".")).arg(repo.join(scripts)).status().unwrap().success());
    fs::write(repo.join("Cargo.lock"), "").unwrap();
    fs::write(repo.join("Cargo.toml"), "rust-version = \"1.100\"\nversion = \"0.1.0\"\n").unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(&repo).env("HOME", root).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["-c", "user.name=test", "-c", "user.email=test@example.org", "commit", "-qm", "sample"]);
    let commit = git(&["rev-parse", "HEAD"]);
    fs::copy(source.join("__fixtures__/docker"), root.join("docker")).unwrap();
    fs::set_permissions(root.join("docker"), fs::Permissions::from_mode(0o700)).unwrap();
    let out = root.join("out");
    let run = Command::new("bash").arg(repo.join(scripts).join("bundle.sh")).arg(&out)
        .env("PATH", format!("{}:/usr/bin:/bin", root.display())).env("HOME", root).output().unwrap();
    assert!(run.status.success(), "{run:?}");
    let metadata = Command::new("python3").args(["-I", "-c", r#"
import sys, tarfile
with tarfile.open(sys.argv[1]) as archive:
    for member in archive:
        assert not (member.uid or member.gid or member.uname or member.gname), "local owner"
        assert not any("xattr" in key for key in member.pax_headers), "extended attributes"
        assert member.name == "accept" or member.name.startswith("accept/")
"#]).arg(out.join("accept-bundle-arm64.tar.gz")).output().unwrap();
    assert!(metadata.status.success(), "{}", String::from_utf8_lossy(&metadata.stderr));
    assert!(Command::new("tar").arg("-xzf").arg(out.join("accept-bundle-arm64.tar.gz"))
        .arg("-C").arg(root).status().unwrap().success());
    let bin = root.join("accept/bin");
    assert_eq!(fs::read(bin.join("workriver-next")).unwrap(), b"development");
    assert_eq!(fs::read(root.join("accept/accept_prepare")).expect("missing preparation helper"), b"prepare");
    assert!(!bin.join("accept_prepare").exists());
    assert_eq!(fs::read(bin.join("workriver")).expect("missing product binary"), b"product");
    assert_eq!(fs::read_to_string(bin.join("commit")).unwrap().trim(), commit);
    let digest = <sha2::Sha256 as sha2::Digest>::digest(b"product").iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(fs::read_to_string(bin.join("workriver.sha256")).unwrap().trim(), format!("{digest}  workriver"));
}

#[path = "accept/product.rs"]
mod product;

#[test]
fn only_claude_outside_the_refusal_control_gets_the_two_cli_rules() {
    use serde_json::{Value, json};
    for (harness, live, refused, allowed) in [
        ("codex", false, false, false),
        ("codex", true, false, false),
        ("claude", false, true, false),
        ("claude", false, false, true),
        ("claude", true, false, true),
    ] {
        let config = tempfile::tempdir().unwrap();
        let file = config.path().join("settings.json");
        let summary = product::claude_settings(harness, live, refused, None, None);
        product::claude_settings(harness, live, refused, None, Some(config.path()));
        assert_eq!(file.try_exists().unwrap(), allowed, "{harness} live={live} refused={refused}");
        if allowed {
            let settings: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
            assert_eq!(settings, json!({"permissions":{"allow":[
                "Bash(workriver brief)", "Bash(workriver chat post:*)"
            ]}}));
            assert!(summary.is_some());
        } else {
            assert_eq!(summary, None);
        }
    }
}

#[test]
fn the_live_summary_says_what_the_two_rules_leave_untested() {
    let summary = product::claude_settings("claude", true, false, None, None).unwrap();
    for fact in ["user decided", "2026-12-22", "acceptance machine", "workriver brief", "workriver chat post",
        "does not show", "safety check", "real sign-in"] {
        assert!(summary.contains(fact), "{summary}");
    }
}

#[test]
fn a_different_commit_binary_or_launch_path_invalidates_the_product() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let binary = root.join("workriver");
    let commit = "0123456789abcdef0123456789abcdef01234567";
    fs::write(root.join("commit"), commit).unwrap();
    fs::write(root.join("workriver.sha256"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  workriver\n").unwrap();
    fs::write(&binary, b"abc").unwrap();
    assert!(product::check(root, &binary, commit).is_ok());
    assert!(product::check(root, &binary, "elsewhere").is_err());
    let other = root.join("workriver-next");
    fs::copy(&binary, &other).unwrap();
    assert!(product::check(root, &other, commit).is_err());
    fs::write(&binary, b"abd").unwrap();
    assert!(product::check(root, &binary, commit).is_err());
}

#[test]
fn only_the_driver_gets_the_disposable_password() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let driver = data.join("driver");
    let helper = |inventory: &str| {
        let mut cmd = Command::new("sh");
        cmd.env("ACCEPT_LEAD","test").current_dir(&data).arg("-c").arg("echo \"$1\"").arg("prepare").arg(inventory);
        cmd
    };
    let mut pipe = Vec::new();
    assert!(product::handoff(helper("no inventory"), &data, "codex", &mut pipe).is_err());
    assert!(pipe.is_empty());
    let inventory = "prepared by the rig, not through the product's page: settings, local machine, codex program, test teamlead";
    product::handoff(helper(inventory), &data, "codex", &mut pipe).unwrap();
    assert!(!driver.try_exists().unwrap());
    assert!(pipe.len() >= 15);
    let mut second = Vec::new();
    product::handoff(helper(inventory), &data, "codex", &mut second).unwrap();
    assert!(pipe != second);

}

#[test]
fn the_driver_checks_the_empty_scene_on_the_product() {
    use serde_json::json;
    let session = json!({"user":true,"machine":{"id":"local"},"version":env!("CARGO_PKG_VERSION")});
    let projects = json!({"items":[]});
    let machines = json!({"this":"local","items":[{"id":"local","state":"active",
        "harnesses":[{"installed":true,"harness":"codex","path":"/test/program"}]}]});
    let ready = |session: &serde_json::Value, projects: &serde_json::Value, machines: &serde_json::Value| product::ready(session, projects, machines, "codex", Path::new("/test/program"));
    assert!(ready(&session, &projects, &machines));
    for (key, value) in [
        ("/session/user",json!(false)), ("/session/version",json!("another")),
        ("/session/machine/id",json!("another")), ("/projects/items",json!([{}])),
        ("/projects/items",json!(null)), ("/machines/items/0/harnesses/0/path",json!("/other")),
        ("/machines/items/0/harnesses/0/installed",json!(false)),
        ("/machines/items/0/state",json!("removed")),
    ] {
        let mut changed = json!({"session":session,"projects":projects,"machines":machines});
        *changed.pointer_mut(key).unwrap() = value;
        assert!(!ready(&changed["session"], &changed["projects"], &changed["machines"]), "{key}");
    }
}

#[path = "accept/judge.rs"]
mod judge;

#[test]
fn replies_need_their_own_thread_sender_and_tool_receipt() {
    use serde_json::json;
    use judge::{Trial, Verdict::*};
    let question = json!({"id":"q","project":"p","author":{"kind":"agent","agent":"lead"},
        "recipient":"manager","place":{"channel":{"kind":"intent","id":"i"},"root":null},
        "text":"Reply to me in this thread with \"accept-agent-reply\"."});
    let reply = json!({"id":"r","project":"p","author":{"kind":"agent","agent":"m"},
        "recipient":"agent:lead","place":{"channel":{"kind":"intent","id":"i"},"root":"q"},
        "text":"accept-agent-reply","delivery":{"agent":"lead","word":"took_effect"}});
    let t = Trial { number:4, manager:"m", project:"p", lead:Some(("i","lead")), root:"q", user_ids:&[] };
    let tools = vec![
        json!({"kind":"tool","body":{"phase":"started","item":"a","tool":"command","input":"workriver chat post --intent i --thread q --to agent:lead --text accept-agent-reply"}}),
        json!({"kind":"tool","body":{"phase":"completed","item":"a","tool":"command","output":"message r to agent:lead","exit":0}}),
    ];
    let judge = |reply, rows| t.judge(&[question.clone(),reply], rows);
    assert_eq!(judge(reply.clone(), &tools), Pass);
    for (key,value) in [
        ("/place/root", json!("elsewhere")), ("/place/channel/id", json!("different")),
        ("/author/agent",json!("other")), ("/recipient",json!("human")), ("/id",json!("old")),
    ] {
        let mut changed = reply.clone();
        *changed.pointer_mut(key).unwrap() = value;
        assert!(matches!(judge(changed, &tools), Fail(_)), "{key}");
    }
    let mut lost = reply.clone();
    lost["delivery"] = json!({"agent":"lead","word":"did_not_take_effect","reason":"no_output"});
    assert!(matches!(judge(lost, &tools), Invalid(_)));
    let mut stolen = reply.clone();
    stolen["author"] = json!({"kind":"user"});
    assert!(matches!(t.judge(&[question.clone(),reply.clone(),stolen], &tools), Fail(_)));
    let claims = [json!({"kind":"message","body":{"text":"workriver chat post: message r to agent:lead DONE"}})];
    assert!(matches!(judge(reply.clone(), &claims), Fail(_)));
    assert!(matches!(judge(reply, &tools[..1]), Invalid(_)));
}

#[test]
fn only_a_prior_compaction_of_this_session_counts() {
    use serde_json::json;
    let launch = json!({"kind":"launch","generation":1,"body":{"session":"one","guide":"workriver brief"}});
    let claim = json!({"kind":"message","generation":1,"body":{"text":"compacted"}});
    let fact = json!({"kind":"compacted","generation":1});
    assert!(!judge::compacted(&[launch.clone(),claim], &[]));
    assert!(judge::compacted(&[launch.clone(),fact.clone()], &[]));
    let other = json!({"kind":"launch","generation":2,"body":{"session":"two"}});
    assert!(!judge::compacted(&[launch,fact,other], &[]));
}

#[test]
fn the_first_reply_requires_brief_and_a_real_post() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let ids = vec!["q".to_string()];
    let t = Trial { number:1, manager:"m", project:"p", lead:None, root:"q", user_ids:&ids };
    let channel = json!({"kind":"project","id":"p"});
    let q = json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
        "place":{"channel":channel,"root":null},"text":questions::user()});
    let reply = json!({"id":"r","project":"p","author":{"kind":"agent","agent":"m"},"recipient":"human",
        "place":{"channel":channel,"root":"q"},"text":"accept-own-cli"});
    let rows = vec![
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"a","input":{"command":"workriver brief"}}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a","output":"You are agent m ..."}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"b","input":{"command":"workriver chat post --project p --thread q --to human --text accept-own-cli"}}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"b","output":"message r to human"}}),
        json!({"kind":"message","body":{"text":"DONE"}}),
    ];
    assert_eq!(t.judge(&[q.clone(),reply.clone()], &rows), Pass);
    assert!(matches!(t.judge(&[q.clone(),reply.clone()], &rows[2..]), Fail(_)));
    assert!(matches!(t.judge(&[q.clone(),reply], &rows[4..]), Fail(_)));
    assert!(matches!(t.judge(&[q.clone()], &rows), Fail(_)));
    assert_eq!(t.judge(&[q], &rows[4..]), Fail("no command tool call"));
}

#[path = "accept/lead.rs"]
mod lead;

#[test]
fn only_the_drivers_order_prompts_the_lead_to_write() {
    use serde_json::json;
    let order = "[workriver] from the user · message m · reply: --intent i --thread m --to human\n\nSend the question in i";
    let reply = "[workriver] from agent m (manager) · message r · reply: --intent i --thread q --to agent:m\n\nSend the question in i";
    for (text, want) in [(order, Some("i")), (reply, None)] {
        let mut sent = None;
        let mut act = |intent: &str| sent = Some(intent.to_owned());
        let claude = lead::answer(&json!({"type":"user","uuid":"x","message":{"content":text}}), &mut act);
        assert_eq!(claude.last().unwrap()["type"], "result");
        assert_eq!(sent.as_deref(), want);
        sent = None;
        let codex = lead::answer(&json!({"id":1,"method":"turn/start","params":{"input":[{"text":text}]}}),
            |intent| sent = Some(intent.to_owned()));
        assert_eq!(codex.last().unwrap()["method"], "turn/completed");
        assert_eq!(sent.as_deref(), want);
    }
}

#[path = "accept/script.rs"]
mod script;

#[test]
fn the_script_takes_the_address_from_the_prompt_once() {
    let mut s = script::Script::default();
    let prompt = format!("[workriver] from agent a (teamlead) · message q · reply: --intent i --thread q --to agent:a\n\n{}", judge::question(4));
    let cmd = s.next(&prompt, "m", false).unwrap();
    assert!(cmd.contains("workriver chat post --intent i --thread q --to agent:a"));
    assert!(cmd.contains("accept-agent-reply"));
    assert_eq!(s.next(&prompt, "m", false), None);
    let id = format!("[workriver] from the user · message r · reply: --project p --thread r --to human\n\n{}", judge::question(7));
    assert!(s.next(&id, "manager-id", false).unwrap().contains("--text manager-id"));
}

#[test]
fn lead_acknowledges_delivery_without_posting_again() {
    use serde_json::json;
    let reply = "[workriver] from agent m (manager) · message r · reply: --intent i --thread q --to agent:m\n\naccept-agent-reply";
    let codex = lead::answer(&json!({"id":1,"method":"turn/start","params":{"input":[{"text":reply}]}}),
        |_| panic!("reply loop"));
    assert!(codex.iter().any(|v| v["method"] == "item/started" && v["params"]["item"]["type"] == "agentMessage"
        && v["params"]["turnId"] == codex[0]["result"]["turn"]["id"]));
    let claude = lead::answer(&json!({"type":"user","uuid":"x","message":{"content":reply}}),
        |_| panic!("reply loop"));
    assert!(claude.windows(2).any(|w| w[0]["event"]["type"] == "message_start"
        && w[0]["event"]["message"]["id"].is_string() && w[1]["event"]["type"] == "content_block_start"
        && w[1]["event"]["index"] == 0));
}

#[test]
fn a_refused_command_is_invalid_but_talking_alone_fails() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let t = Trial { number:1, manager:"m", project:"p", lead:None, root:"q", user_ids:&["q".into()] };
    let messages = [json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
        "place":{"channel":{"kind":"project","id":"p"},"root":null},"text":questions::user()})];
    let talk = json!({"kind":"message","body":{"text":"DONE"}});
    assert!(matches!(t.judge(&messages, &[talk]), Fail(_)));
    let start = json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"a","input":{"command":"workriver brief"}}});
    let refusal = "Auto mode is unavailable: its safety check does not run for this session, so Bash was not run.";
    let end = json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a","error":true,"output":refusal}});
    assert_eq!(t.judge(&messages, &[start.clone(),end]), Invalid(refusal));
    let denied = json!({"kind":"request","body":{"kind":"denied","summary":"workriver brief","why":"Refused by review","why_kind":"auto_review"}});
    let mut denied = denied;
    denied["body"]["item"] = json!("a");
    let mut combined = start.clone();
    combined["body"]["input"] = json!("workriver brief && workriver chat post");
    let not_run = json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a"}});
    assert_eq!(t.judge(&messages, &[combined,denied,not_run]), Invalid("Refused by review"));
    let exit = json!({"kind":"tool","body":{"phase":"completed","item":"a","exit":2,"output":"bad argument"}});
    assert!(matches!(t.judge(&messages, &[start,exit]), Fail(_)));
}

#[test]
fn a_refused_brief_followed_by_a_post_is_invalid() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let ids = vec!["q".to_string()];
    let t = Trial { number:1, manager:"m", project:"p", lead:None, root:"q", user_ids:&ids };
    let channel = json!({"kind":"project","id":"p"});
    let q = json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
        "place":{"channel":channel,"root":null},"text":questions::user()});
    let reply = json!({"id":"r","project":"p","author":{"kind":"agent","agent":"m"},"recipient":"human",
        "place":{"channel":channel,"root":"q"},"text":"accept-own-cli"});
    let refusal = "Auto mode is unavailable: its safety check does not run for this session, so Bash was not run.";
    let rows = vec![
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"a","input":{"command":"workriver brief"}}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a","error":true,"output":refusal}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"b","input":{"command":"workriver chat post --project p --thread q --to human --text accept-own-cli"}}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"b","output":"message r to human"}}),
    ];
    let v = t.judge(&[q, reply], &rows);
    assert_eq!(v, Invalid(refusal));
}

#[test]
fn the_id_answer_must_hold_the_managers_full_id() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let ids = vec!["q".to_string()];
    let t = Trial { number:7, manager:"0190-manager", project:"p", lead:None, root:"q", user_ids:&ids };
    let channel = json!({"kind":"project","id":"p"});
    let q = json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
        "place":{"channel":channel,"root":null},"text":judge::question(7)});
    let reply = |text: &str| json!({"id":"r","project":"p","author":{"kind":"agent","agent":"0190-manager"},
        "recipient":"human","place":{"channel":channel,"root":"q"},"text":text});
    let rows = [json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"b","input":"workriver chat post --project p --thread q --to human --text 0190-manager"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"b","output":"message r to human","exit":0}})];
    assert_eq!(t.judge(&[q.clone(), reply("I am 0190-manager")], &rows), Pass);
    assert!(matches!(t.judge(&[q, reply("accept-own-cli")], &rows), Fail(_)));
}

#[test]
fn a_denial_matches_the_claude_call_even_when_the_words_change() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let t = Trial { number:1, manager:"m", project:"p", lead:None, root:"q", user_ids:&["q".into()] };
    let messages = [json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
        "place":{"channel":{"kind":"project","id":"p"},"root":null},"text":questions::user()})];
    let rows = |call: &str| [
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"a","call":"toolu_0","input":"workriver brief"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a","call":"toolu_0","error":true,"output":"Other words"}}),
        json!({"kind":"notice","raw":json!({"type":"result","permission_denials":[{"tool_name":"Bash","tool_use_id":call}]}).to_string()}),
    ];
    assert!(matches!(t.judge(&messages, &rows("another")), Fail(_)));
    assert_eq!(t.judge(&messages, &rows("toolu_0")), Invalid("Other words"));
}

#[test]
fn a_later_successful_brief_keeps_the_first_refusal_in_the_report() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let t = Trial { number:1, manager:"m", project:"p", lead:None, root:"q", user_ids:&["q".into()] };
    let messages = [
        json!({"id":"q","project":"p","author":{"kind":"user"},"recipient":"manager",
            "place":{"channel":{"kind":"project","id":"p"},"root":null},"text":questions::user()}),
        json!({"id":"r","project":"p","author":{"kind":"agent","agent":"m"},"recipient":"human",
            "place":{"channel":{"kind":"project","id":"p"},"root":"q"},"text":"accept-own-cli"}),
    ];
    let rows = [
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"a","input":"workriver brief"}}),
        json!({"kind":"request","body":{"kind":"denied","item":"a","why_kind":"auto_review","why":"Review refused"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"a"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"b","input":"workriver brief"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"b","output":"You are agent m ..."}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"started","item":"c","input":"workriver chat post"}}),
        json!({"kind":"tool","body":{"tool":"command","phase":"completed","item":"c","output":"message r to human"}}),
    ];
    let mut refusals = vec![];
    assert_eq!(t.assess(&messages, &rows, &mut refusals), Pass);
    assert_eq!(refusals, ["Review refused"]);
}

impl judge::Trial<'_> {
    fn judge<'r>(&self, messages: &[serde_json::Value], rows: &'r [serde_json::Value]) -> judge::Verdict<'r> {
        self.assess(messages, rows, &mut Vec::new())
    }
}

#[test]
fn a_resumed_session_is_another_start_even_before_the_question() {
    use serde_json::json;
    let mut before = vec![json!({"kind":"launch","generation":1,"body":{"session":"one"}}),
        json!({"kind":"compacted","generation":1})];
    let first = json!({"kind":"prompt","generation":1});
    let resumed = json!({"kind":"turn","generation":2});
    assert!(judge::compacted(&before, std::slice::from_ref(&first)));
    assert!(!judge::compacted(&before, &[first,resumed.clone()]));
    before.push(json!({"kind":"launch","generation":2,"body":{"session":"one","resumed":true}}));
    assert!(!judge::compacted(&before, std::slice::from_ref(&resumed)));
    before.push(json!({"kind":"compacted","generation":2}));
    assert!(judge::compacted(&before, &[resumed]));
}

#[test]
fn a_foreign_user_post_fails_only_its_own_trial() {
    use serde_json::json;
    let old = json!({"id":"old","author":{"kind":"user"}});
    let new = json!({"id":"new","author":{"kind":"user"}});
    let mut messages = vec![old.clone(),new.clone()];
    judge::new_messages(&mut messages, &mut vec![old]);
    assert_eq!(messages, [new]);
}

#[test]
fn a_user_post_between_trials_is_judged_once_at_the_next_trial() {
    use judge::{Trial, Verdict::*};
    use serde_json::json;
    let post = |id: &str| json!({"id":id,"author":{"kind":"user"}});
    let mut judged = vec![];
    let mut first = vec![post("first")];
    judge::new_messages(&mut first, &mut judged);

    // A stray post arrives during preparation, after the previous judgement.
    let mut next = vec![post("first"), post("stray"), post("preparation"), post("question")];
    let mut last = next.clone();
    judge::new_messages(&mut next, &mut judged);
    assert_eq!(next, [post("stray"), post("preparation"), post("question")]);
    let users = ["first".into(), "preparation".into(), "question".into()];
    let trial = Trial { number:7, manager:"m", project:"p", lead:None, root:"question", user_ids:&users };
    assert_eq!(trial.judge(&next, &[]), Fail("user message not sent by the driver"));

    last.push(post("last"));
    judge::new_messages(&mut last, &mut judged);
    assert_eq!(last, [post("last")]);
}

#[test]
fn the_path_sets_the_default_model_even_for_a_worker_started_without_one() {
    let root=tempfile::tempdir().unwrap();
    product::claude_settings("claude",false,false,Some("claude-haiku-5-5"),Some(root.path()));
    let settings:serde_json::Value=serde_json::from_slice(&fs::read(root.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["model"],"claude-haiku-5-5");
}

#[allow(dead_code)]
#[path="accept/path_script.rs"]
mod path_script;

#[test]
fn only_the_claude_stand_in_asks_for_the_script_actions() {
    let root=tempfile::tempdir().unwrap();
    for live in [true,false] {
        let line=product::claude_settings("claude",live,false,Some("claude-haiku-5-5"),Some(root.path())).unwrap();
        let settings:serde_json::Value=serde_json::from_slice(&fs::read(root.path().join("settings.json")).unwrap()).unwrap();
        if live {
            assert_eq!(settings,serde_json::json!({"model":"claude-haiku-5-5"}));
        } else {
            let rules=&settings["permissions"];
            assert!(rules.get("allow").is_none());
            let ask=rules["ask"].as_array().expect("expected ask rules for the scripted calls");
            for action in ["Bash(workriver brief)","Bash(workriver task start *)","Bash(git rev-parse HEAD)","Bash(echo blue >> notes.txt)"] {
                assert!(ask.iter().any(|s|s==action),"{action} missing");
            }
            assert!(!ask.iter().any(|s|matches!(s.as_str(), Some("Bash"|"Bash(*)"|"Bash(workriver *)"|"Bash(git *)"))));
            assert!(line.contains("ask") && line.contains("automatic check"));
        }
    }
}
