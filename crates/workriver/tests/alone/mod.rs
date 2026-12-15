//! A fork in another test thread inherits every open descriptor until exec,
//! including a lock this test expects to be free when its last handle drops.

/// Run this test in a fresh copy of its own test binary. The parent checks
/// the result and returns. Only the named child's test thread runs the body.
pub fn in_parent() -> bool {
    let thread = std::thread::current();
    let name = thread.name().expect("libtest names the thread after the test");
    if std::env::var("WORKRIVER_ALONE").as_deref() == Ok(name) {
        return false;
    }
    // Leave capture to the parent so --ignored --nocapture still shows measurements.
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--include-ignored", "--nocapture"])
        .env("WORKRIVER_ALONE", name)
        .output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{name}: {}", out.status);
    // A filter matching no test also exits successfully.
    assert!(stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed;")), "{name} did not run");
    true
}
