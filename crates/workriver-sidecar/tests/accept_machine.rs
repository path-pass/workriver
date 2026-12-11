//! The acceptance machine's scripts, without a machine (docs/design/next/accept-ec2.md): each
//! parses, and ec2.sh walks a whole run and its refusals against a stand-in AWS CLI
//! (`accept/machine/ec2_test.sh`, `accept/machine/__fixtures__/aws`). No AWS call is made.

use std::path::{Path, PathBuf};
use std::process::Command;

fn machine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/accept/machine")
}

#[test]
fn every_script_parses() {
    for s in ["bundle.sh", "container.sh", "setup.sh", "run.sh", "ec2.sh", "ec2_test.sh"] {
        let ok = Command::new("bash").arg("-n").arg(machine().join(s)).status().unwrap().success();
        assert!(ok, "{s} does not parse");
    }
    for p in ["proxy.py", "upload.py", "__fixtures__/aws"] {
        let src = machine().join(p);
        let ok = Command::new("python3")
            .args(["-I", "-c", "import ast, sys; ast.parse(open(sys.argv[1]).read())"])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{p} does not parse");
    }
}

#[test]
fn ec2_sh_runs_a_whole_run_and_refuses_what_it_must() {
    let out = Command::new("bash").arg(machine().join("ec2_test.sh")).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("ec2_test: all passed"), "{text}");
}
