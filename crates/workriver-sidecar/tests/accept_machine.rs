//! The acceptance machine's scripts, without a machine (docs/design/next/accept-ec2.md): each
//! parses, ec2.sh walks a whole run of each mode and its refusals against a stand-in AWS CLI
//! (`accept/machine/ec2_test.sh`, `accept/machine/__fixtures__/aws`), and the Claude half's key
//! broker runs against a stand-in upstream on 127.0.0.1 (`accept/machine/broker_test.py`), and the
//! signin mode's fixture and case driver run against a fake Claude CLI on 127.0.0.1
//! (`accept/machine/signin_test.py`, `accept/machine/__fixtures__/fake_claude`), and what it
//! changes on the machine is removed by its own tag against a hosts file and a fake iptables of
//! the test's own (`accept/machine/signin_state_test.sh`). No AWS call is
//! made, no key is real, no model runs, no real CLI starts.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn machine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/accept/machine")
}

#[test]
fn every_shell_script_parses() {
    for s in ["bundle.sh", "container.sh", "setup.sh", "check.sh", "run.sh", "ec2.sh", "ec2_test.sh", "signin.sh", "signin_state.sh", "signin_state_test.sh", "__fixtures__/iptables", "__fixtures__/docker"] {
        let ok = Command::new("bash").arg("-n").arg(machine().join(s)).status().unwrap().success();
        assert!(ok, "{s} does not parse");
    }
}

fn probe(program: &str, args: &[&str]) -> (bool, String) {
    match Command::new(program).args(args).output() {
        Ok(out) => {
            let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            (out.status.success(), text.trim().to_owned())
        }
        Err(error) => (false, error.to_string()),
    }
}

// Share the probe and its diagnostic across the four independent tests.
fn require_python() {
    static CHECK: OnceLock<Result<(), String>> = OnceLock::new();
    if let Err(message) = CHECK.get_or_init(python_prerequisites) {
        panic!("{message}");
    }
}

// scan.py uses assignment expressions,
// ec2.sh needs the tarfile data filter (also backported), and signin_fixture.py sets
// TLS 1.2 as its minimum. The two HTTPS tests make certificates with the OpenSSL CLI.
fn python_prerequisites() -> Result<(), String> {
    let (python_ok, python) = probe("python3", &["-I", "-c", r#"
import sys
print("Python", sys.version.split()[0], flush=True)
import ssl, tarfile
data_filter = hasattr(tarfile, "data_filter")
print(ssl.OPENSSL_VERSION, "TLS 1.2:", ssl.HAS_TLSv1_2, "tarfile.data_filter:", data_filter)
sys.exit(not (sys.version_info >= (3, 8) and ssl.HAS_TLSv1_2 and data_filter))
"#]);
    let (openssl_ok, openssl) = probe("openssl", &["version"]);
    if python_ok && openssl_ok && openssl.starts_with("OpenSSL ") {
        Ok(())
    } else {
        Err(format!(
            "machine acceptance needs Python >= 3.8 with tarfile.data_filter and TLS 1.2, and the OpenSSL CLI for fixture certificates. Found on PATH: python3: {python}; openssl: {openssl}"
        ))
    }
}

#[test]
fn every_python_script_parses() {
    require_python();
    for p in ["machine_port.py", "port_test.py", "path_test.py", "proxy.py", "broker.py", "broker_test.py", "scan.py", "upload.py", "__fixtures__/aws", "signin_fixture.py", "signin_cases.py", "signin_test.py", "__fixtures__/fake_claude"] {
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
fn the_broker_forwards_the_runs_model_alone_with_the_key_and_logs_no_content() {
    require_python();
    let out = Command::new("python3").arg("-I").arg(machine().join("broker_test.py")).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("broker_test: all passed"), "{text}");
}

#[test]
fn ec2_sh_runs_a_whole_run_and_refuses_what_it_must() {
    require_python();
    let out = Command::new("bash").arg(machine().join("ec2_test.sh")).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("ec2_test: all passed"), "{text}");
}

#[test]
fn the_signin_driver_measures_a_fake_cli_against_its_fixture() {
    require_python();
    let out = Command::new("python3").arg("-I").arg(machine().join("signin_test.py")).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("signin_test: all passed"), "{text}");
}

#[test]
fn the_signin_state_is_found_by_its_tag_and_removed() {
    let out = Command::new("bash").arg(machine().join("signin_state_test.sh")).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("signin_state_test: all passed"), "{text}");
}

#[test]
fn only_the_new_machine_listener_is_opened_and_it_is_removed_even_on_failure() {
    require_python();
    let out = Command::new("python3").args(["-I", "-B"]).arg(machine().join("port_test.py")).output().unwrap();
    assert!(out.status.success() && out.stdout == b"port_test: all passed\n", "{out:?}");
}

#[test]
fn the_direct_path_checks_the_archive_and_subprocess_output_before_release() {
    require_python();
    let out = Command::new("python3").args(["-I", "-B"]).arg(machine().join("path_test.py")).output().unwrap();
    assert!(out.status.success() && out.stdout == b"path_test: all passed\n", "{out:?}");
}
