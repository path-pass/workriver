//! The same delivery and CLI transcript drives both stand-ins.
#[path = "accept/path_script.rs"]
mod path_script;

#[test]
fn the_team_uses_receipts_and_the_original_thread() {
    let rules = path_script::ask(std::path::Path::new("/run/test"), "claude-haiku-5-5");
    assert!(
        rules
            .iter()
            .any(|s| s == "Bash(git -C /run/test/notes worktree add -b feat/blue /run/test/blue main)")
    );
    for (harness, model) in [("codex", "openai.gpt-6-luna"), ("claude", "claude-haiku-5-5")] {
        let mut s = path_script::Script::new(harness, model, "/run/test", "machine", "repo");
        let mut turn = |id: &str, about: &str, to: &str, text: &str| {
            let p = format!("[workriver] from workriver · message {id}{about} · reply: {to}\n\n{text}");
            let mut cmds = vec![];
            let mut last = "";
            while let Some(cmd) = s.next(&p, last) {
                last = if cmd.starts_with("workriver intent add ") {
                    "intent i draft"
                } else if cmd.starts_with("workriver line add ") {
                    "line l open"
                } else if cmd.starts_with("workriver agent start ") {
                    "agent w starting"
                } else if cmd.contains("--kind implement") {
                    "task t todo"
                } else if cmd.contains("--kind review") {
                    "task v todo"
                } else if cmd.contains("--new reader") {
                    "task v assigned to agent b"
                } else if cmd.contains("rev-parse") {
                    "1111111111111111111111111111111111111111"
                } else {
                    "OK"
                };
                cmds.push(cmd);
            }
            assert!(s.next(&p, last).is_none());
            cmds.join("\n")
        };
        let addr = "--intent i";
        let ask = turn("root", "", "--project p --thread root --to human", path_script::OPEN);
        assert!(ask.contains("intent delegate i --machine machine"), "{ask}");
        let plan = turn("d", " · about intent i", addr, "This intent is delegated to you.");
        assert!(
            plan.contains("task assign t w")
                && plan.contains(&format!("agent start i writer --harness {harness} --dir /run/test/blue"))
                && !plan.contains("--model"),
            "{plan}"
        );
        let work = turn("assign", " · about task t", addr, "Assigned to you.");
        assert!(work.contains("task evidence t") && work.contains("task deliver t"));
        let reader = turn("written", " · about task t", addr, "Blue added");
        assert!(reader.contains(&format!("task assign v --new reader --harness {harness} --model {model} --dir")), "{reader}");
        if harness == "claude" {
            assert!(rules.contains(&"Bash(workriver agent start * writer --harness claude --dir /run/test/blue)".into()));
            assert!(rules.contains(&format!("Bash(workriver task assign * --new reader --harness claude --model {model} --dir /run/test/blue)")));
        }
        assert!(turn("read", " · about task v", addr, "Assigned to you.").contains("--reviewed 1111111111"));
        let gate = turn("checked", " · about task v", addr, "Blue checked");
        assert!(gate.contains("agent close b") && gate.contains("--kind gate"), "{gate}");
        assert!(turn("answer", " · about task g", addr, "The user answered the gate: done.").contains("merge request l"));
        assert!(
            turn(
                "merge",
                " · about merge_request q",
                addr,
                "Merge request: branch feat/blue at SHA."
            )
            .contains("--to teamlead")
        );
        let done = turn("go", "", addr, "Merge now");
        assert!(
            done.contains("push origin main") && done.contains("merge done q") && done.contains("team finish i"),
            "{done}"
        );
        let reply = turn(
            "closed",
            " · about intent i",
            addr,
            "The team is closed: the intent can be done.",
        );
        assert!(reply.contains("--project p --thread root --to human") && reply.contains("1111111111"));
    }
}

#[test]
fn a_path_rehearsal_runs_only_the_selected_client_and_cannot_certify_the_old_batch() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let stem = "accept-bundle-arm64";
    fs::write(dir.join(format!("{stem}.tar.gz")), b"bundle").unwrap();
    fs::write(dir.join(format!("{stem}.sha256")), b"test").unwrap();
    let docker = dir.join("docker");
    // Execute the container's shell with a recording replacement for its setup and runner.
    fs::write(
        &docker,
        r#"#!/bin/bash
set -euo pipefail
for arg in "$@"; do
    source_text=$arg
    case "$arg" in
        PROOF=*|OWNER=*|GROUP=*|ARCHIVE=*) export "$arg";;
        *:/export) export_dir=${arg%:/export};;
    esac
done
export SHA=test B=bundle ACCEPT_RESOLVER=127.0.0.1
sha256sum() { cat >/dev/null; }
tar() { :; }
bash() {
    echo "$@" >> "$PWD/actions"
    if [[ "$1" == */run.sh ]]; then
        echo checked > "$PWD/accept-$3-dry-$ACCEPT_RUN_ID.tar.gz"
        if [ "$RESULT" = 7 ]; then echo 'run: stopped cli_path before verdict'; return 7; fi
        echo 'run: verdict cli_path PASS'
    fi
}
source_text=${source_text//\/var\/lib\/accept\/evidence/\$PWD}
source_text=${source_text//\/export/\$export_dir}
eval "$source_text"
"#,
    )
    .unwrap();
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o700)).unwrap();
    let machine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/accept/machine");
    for (harness, code) in [("codex", 0), ("claude", 7)] {
        fs::write(dir.join("actions"), "").unwrap();
        let mut run = Command::new("bash");
        let target = dir.join("chosen folder");
        if code == 7 {
            run.env("ACCEPT_REHEARSAL_OUT", &target);
        }
        let output = run.arg(machine.join("container.sh"))
            .env("TMPDIR", dir)
            .env("RESULT", code.to_string())
            .args([".", "arm64", &format!("path-{harness}")])
            .current_dir(dir)
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let log = String::from_utf8(output.stdout).unwrap();
        let path = log.lines().find_map(|l| l.strip_prefix("container: archive ")).expect("missing archive path");
        let archive = std::path::Path::new(path);
        assert_eq!(fs::read_to_string(archive).unwrap(), "checked\n");
        assert_eq!(archive.parent().unwrap().parent(), Some(dir));
        if code == 7 {
            assert_eq!(archive.parent(), Some(target.as_path()));
        }
        let actions = fs::read_to_string(dir.join("actions")).unwrap();
        assert!(
            actions.contains("setup.sh path")
                && actions.contains(&format!("run.sh dry {harness} cli_path"))
                && actions.lines().count() == 2,
            "{actions}"
        );
        assert!(!dir.join(format!("{stem}.proved")).exists());
    }
}

#[test]
fn a_container_queries_no_instance_identity() {
    let source = include_str!("accept/machine/run.sh");
    let function = source.split_once("imds() {").unwrap().1.split_once("\n}").unwrap().0;
    for container in [true, false] {
        let out = std::process::Command::new("bash")
            .args([
                "-c",
                &format!("curl() {{ echo called >&2; }}\nimds() {{{function}\n}}\nimds identity"),
            ])
            .env("ACCEPT_CONTAINER", if container { "1" } else { "" })
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stderr.is_empty(), container);
    }
}

#[test]
fn metadata_needs_a_root_control_and_a_refusal_for_each_reachable_address() {
    let script = include_str!("accept/machine/run.sh");
    let checks = script.split_once("fail_rule()").unwrap().1.split_once("# What root knows").unwrap().0;
    let shell = format!(r#"
cases=cli_path
id() {{ echo 123; }}
iptables() {{ [ "$fault" != no4 ]; }}
ip6tables() {{ [ "$fault" != no6 ]; }}
as_rig() {{ user=rig "$@"; }}
curl() {{
    local family=4
    [[ "$*" == *fd00:ec2::254* ]] && family=6
    echo "$user$family" >&2
    case "$user$family:$fault" in
        root4:control|root6:absent) return 7 ;;
        root4:wrong) echo 200 ;;
        root*:*) echo 401 ;;
        rig4:leak4|rig6:leak6) echo 401 ;;
        rig6:timeout) return 28 ;;
        *) return 7 ;;
    esac
}}
fail_rule(){checks}
"#);
    for (fault, code) in [("good",0),("absent",0),("container",0),("no4",5),("no6",5),
        ("control",5),("wrong",5),("leak4",5),("leak6",5),("timeout",5)] {
        let out = std::process::Command::new("/bin/bash").args(["-euc",&shell])
            .env_clear().env("PATH","/nonexistent").env("fault",fault).env("user","root")
            .env("ACCEPT_CONTAINER",if fault=="container" {"1"} else {""}).output().unwrap();
        assert_eq!(out.status.code(),Some(code),"{fault}: {out:?}");
        let probes = String::from_utf8(out.stderr).unwrap();
        let record = String::from_utf8(out.stdout).unwrap();
        match fault {
            "good" => {
                assert_eq!(probes,"root4\nrig4\nroot6\nrig6\n");
                assert!(record.contains("IPv4") && record.contains("IPv6"));
            }
            "absent" => {
                assert_eq!(probes,"root4\nrig4\nroot6\n");
                assert!(record.contains("no IPv6 metadata endpoint on this machine: root cannot reach it either"));
            }
            "container" => assert!(probes.is_empty()),
            _ => {}
        }
    }
}

#[test]
fn direct_setup_blocks_only_instance_metadata_for_the_rig_user() {
    let script = include_str!("accept/machine/setup.sh");
    let rules = script
        .split_once("step \"the rule\"")
        .unwrap()
        .1
        .split_once("\nstep ")
        .unwrap()
        .0;
    let state = tempfile::tempdir().unwrap();
    let out = std::process::Command::new("/bin/bash")
        .current_dir(state.path())
        .args([
            "-euc",
            &format!(
                r#"
id() {{ echo 123; }}
rule() {{
    local family=$1; shift
    if [ "$1" = -C ]; then [ -f "$family" ]; return; fi
    echo "$family $*"
    : > "$family"
}}
iptables() {{ rule v4 "$@"; }}
ip6tables() {{ rule v6 "$@"; }}
for pass in 1 2; do (
{rules}
); done
"#
            ),
            "setup",
            "path",
        ])
        .env_clear()
        .env("PATH", "/nonexistent")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        concat!(
            "v4 -I OUTPUT -m owner --uid-owner 123 -d 169.254.169.254 -j REJECT\n",
            "v6 -I OUTPUT -m owner --uid-owner 123 -d fd00:ec2::254 -j REJECT\n"
        )
    );
}

#[test]
fn a_brief_quoting_the_delivery_cannot_replace_it() {
    use serde_json::json;
    let head = "[workriver] from human · message root · reply: --project p --thread root --to human";
    let opening = format!("{head}\n\n{}", path_script::OPEN);
    let prompt = json!({"role":"user","content":[{"type":"text","text":opening}]});
    let reply = json!({"role":"user","content":[{"type":"tool_result",
        "content":format!("Channel (last 10)\n{head}\n  | {}", path_script::OPEN)}]});
    let mut script = path_script::Script::new("claude", "claude-haiku-5-5", "/run/test", "machine", "repo");
    let mut messages = vec![prompt];
    assert_eq!(script.next(path_script::claude_prompt(&messages), "").as_deref(), Some("workriver brief"));
    messages.push(json!({"role":"assistant","content":[{"type":"tool_use","name":"Bash"}]}));
    messages.push(reply);
    assert_eq!(
        script.next(path_script::claude_prompt(&messages), "").as_deref(),
        Some("workriver intent add p --title Blue --text Add-blue")
    );
    let nested = json!({"role":"user","content":[{"type":"tool_result","content":opening}]});
    assert_eq!(path_script::claude_prompt(&[nested]), "");
    assert_eq!(path_script::claude_prompt(&[json!({"role":"user","content":opening})]), opening);
}
