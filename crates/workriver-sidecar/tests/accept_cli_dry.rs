//! Offline checks of the release binary and the whole path.
use std::{fs, path::Path, process::Command};
use std::os::unix::fs::PermissionsExt;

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
    assert!(!root.join("accept/accept_prepare").exists());
    assert!(!bin.join("accept_prepare").exists());
    assert_eq!(fs::read(bin.join("workriver")).expect("missing product binary"), b"product");
    assert_eq!(fs::read_to_string(bin.join("commit")).unwrap().trim(), commit);
    let digest = <sha2::Sha256 as sha2::Digest>::digest(b"product").iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(fs::read_to_string(bin.join("workriver.sha256")).unwrap().trim(), format!("{digest}  workriver"));
}

#[path = "claude/traffic.rs"]
mod traffic;

#[test]
fn only_live_direct_claude_omits_the_three_traffic_overrides() {
    let quiet = [
        ("DISABLE_AUTOUPDATER", "1"),
        ("DISABLE_TELEMETRY", "1"),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ];
    assert!(traffic::overrides(true, true, "claude").is_empty());
    assert_eq!(traffic::overrides(true, false, "claude"), quiet);
    for live in [true, false] {
        assert_eq!(traffic::overrides(false, live, "claude"), quiet);
        assert_eq!(traffic::overrides(true, live, "codex"), quiet);
    }
}

#[path = "accept/product.rs"]
mod product;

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
    let driver = data.join("driver");
    let helper = |code: &str| {
        let mut cmd = Command::new("sh");
        cmd.current_dir(root.path()).arg("-c").arg(code);
        cmd
    };
    let mut pipe = Vec::new();
    fs::create_dir(&data).unwrap();
    assert!(product::handoff(helper("echo initialized"), &data, &mut pipe).is_err());
    assert!(pipe.is_empty());
    fs::remove_dir(&data).unwrap();
    product::handoff(helper("echo initialized"), &data, &mut pipe).unwrap();
    assert!(!driver.try_exists().unwrap());
    assert!(pipe.len() >= 15);
    let mut second = Vec::new();
    fs::remove_dir(&data).unwrap();
    product::handoff(helper("echo initialized"), &data, &mut second).unwrap();
    assert!(pipe != second);
    fs::remove_dir(&data).unwrap();
    let mut failed = Vec::new();
    assert!(product::handoff(helper("exit 1"), &data, &mut failed).is_err());
    assert!(failed.is_empty());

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
    let mut extra = machines.clone();
    extra["items"][0]["harnesses"].as_array_mut().unwrap().push(json!({"harness":"claude","installed":true}));
    assert!(!ready(&session, &projects, &extra));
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
fn only_confirm_the_program_checked_on_this_machine() {
    use serde_json::json;
    let found = json!({"machine":"here","request":"r","programs":[
        {"harness":"codex","path":"/cli","version":"1","reason":null}]});
    for (answer, confirmed, pass) in [
        ((200,found.clone()),json!("added"),true),
        ((200,found.clone()),found.clone(),false),
        ((200,json!({"machine":"here","request":"r","programs":[{"harness":"codex","path":"/cli","version":""}]})),json!(null),false),
        ((503,json!({"code":"projects.no_answer"})),json!(null),false),
        ((200,json!({"machine":"other","request":"r","programs":found["programs"]})),json!(null),false),
        ((200,json!({"machine":"here","request":"r","programs":[{"harness":"codex","path":"/other","version":"1"}]})),json!(null),false),
    ] {
        let mut calls = vec![];
        let result = product::add_harness("here","codex",Path::new("/cli"),|route, body| {
            assert_eq!(route,"/api/machines/here/harnesses");
            calls.push(body.clone());
            Ok(if calls.len()==1 { answer.clone() } else { (200,confirmed.clone()) })
        });
        assert_eq!(result.is_ok(),pass);
        if answer.0 == 503 { assert!(result.unwrap_err().contains("projects.no_answer")); }
        let mut expected = vec![json!({"programs":[{"harness":"codex","path":"/cli"}]})];
        if !confirmed.is_null() { expected.push(json!({"confirm":"r"})); }
        assert_eq!(calls,expected);
    }
}

#[test]
fn the_path_sets_the_default_model_even_for_a_worker_started_without_one() {
    let root=tempfile::tempdir().unwrap();
    product::claude_settings("claude",false,"claude-haiku-5-5",Some(root.path()));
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
        let line=product::claude_settings("claude",live,"claude-haiku-5-5",Some(root.path())).unwrap();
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
            assert!(line.contains("ask") && line.contains("automatic check") && line.contains("/api/hello"));
        }
    }
}
