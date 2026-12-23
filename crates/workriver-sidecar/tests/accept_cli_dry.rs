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
