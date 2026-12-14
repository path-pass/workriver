//! The runner owns the directory, including when a killed case cannot run Drop.
//! A role registers before doing any work. Renaming the register closes admission:
//! a fixture racing cleanup either left its identity or cannot start.
use super::*;
use std::fs;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use workriver_sidecar::process::{self, System};
use workriver_sidecar::testing::signal_checked;

const REGISTER: &str = "WORKRIVER_CASE_REGISTER";
const CASE: &str = "WORKRIVER_CASE_ID";

fn identity(name: &str) -> (u32, u64) {
    let (pid, start) = name.split_once('-').unwrap();
    (pid.parse().unwrap(), start.parse().unwrap())
}

pub fn register(is_case: bool) {
    let Some(register) = std::env::var_os(REGISTER) else { return };
    let pid = std::process::id();
    let start = process::start(pid).unwrap();
    let name = format!("{pid}-{start}");
    if is_case {
        // SAFETY: at the case's entry, before any other thread starts.
        unsafe { std::env::set_var(CASE, name) };
    } else {
        let path = PathBuf::from(register).join(name);
        fs::File::create_new(&path).expect("the runner still owns this case");
        // The directory could have been renamed during the create.
        assert!(path.exists(), "the runner already closed this case");
    }
}

/// The case can outlive several daemons. Only its death cancels a hold.
pub fn case_gone() -> impl Fn() -> bool {
    let case = std::env::var(CASE).ok().map(|name| identity(&name));
    move || case.is_some_and(|(pid, start)| process::runs(&System, pid, start) == Ok(false))
}

/// Keep the owner outside the caller's process group so it can also clean up
/// when a cancelled job takes the runner away.
pub fn run(name: &str, ignored: bool) -> bool {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.process_group(0).args(["--own", name, &std::process::id().to_string()]).stdin(Stdio::null());
    if ignored {
        cmd.arg("--ignored");
    }
    cmd.status().unwrap().success()
}

pub fn own(name: &str, parent: u32) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let live = root.join("live");
    fs::create_dir(&live).unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--case", name]).env("TMPDIR", &root).env(REGISTER, &live);
    if timing() {
        cmd.arg("--ignored");
    }
    let mut case = cmd.spawn().unwrap();
    let mut cancelled = false;
    let status = loop {
        if let Some(status) = case.try_wait().unwrap() {
            break status;
        }
        // SAFETY: getppid takes no arguments. An orphan no longer has this parent.
        if unsafe { libc::getppid() } != parent as i32 || Instant::now() >= *CASE_END {
            eprintln!("{name}: the runner disappeared or the case hung");
            cancelled = true;
            case.kill().unwrap();
            break case.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let closed = root.join("closed");
    fs::rename(live, &closed).unwrap();
    let mut left = Vec::new();
    let mut unread = std::collections::BTreeSet::new();
    for entry in fs::read_dir(&closed).unwrap() {
        let entry = entry.unwrap();
        let file = entry.file_name();
        let (pid, start) = identity(file.to_str().unwrap());
        match process::runs(&System, pid, start) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(why) => {
                // The send checks the identity independently. Still fail the case.
                unread.insert((pid, start, why));
            }
        }
        signal_checked(pid, start, libc::SIGKILL);
        left.push((pid, start));
    }
    let mut survivors = left.clone();
    let end = Instant::now() + READ_BACK;
    loop {
        survivors.retain(|&(p, s)| match process::runs(&System, p, s) {
            Ok(runs) => runs,
            Err(why) => {
                unread.insert((p, s, why));
                true
            }
        });
        if survivors.is_empty() || Instant::now() >= end {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    dir.close().unwrap();
    assert!(survivors.is_empty() && unread.is_empty(), "could not end fixtures of {name}: exit unconfirmed {survivors:?}, read failures {unread:?}");
    if name == "killed_while_held" && !cancelled {
        assert_eq!(status.signal(), Some(libc::SIGKILL));
        assert!(!left.is_empty(), "the owner had no held process to end");
        return true;
    }
    assert!(!status.success() || left.is_empty(), "{name} left fixtures: {left:?}");
    status.success()
}

pub fn killed_while_held() {
    assert!(std::env::var_os(REGISTER).is_some(), "run this case through the runner");
    let dir = tempfile::tempdir().unwrap();
    let hold = dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    fs::write(hold, "").unwrap();
    let x = c.start_x_held();
    let (pid, start) = sidecar_of(&c.dir(&x)).unwrap();
    // This worker cannot notice the case's death. Only the owner can end it.
    assert!(signal_checked(pid, start, libc::SIGSTOP));
    let me = std::process::id();
    signal_checked(me, process::start(me).unwrap(), libc::SIGKILL);
    panic!("the case was not killed");
}
