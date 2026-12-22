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
