//! The runner owns the directory, including when a killed case cannot run Drop.
//! A role registers before doing any work. Renaming the register closes admission:
//! a fixture racing cleanup either left its stop channel or cannot start.
use super::*;
use std::fs;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use workriver_sidecar::process::{self, System};

const REGISTER: &str = "WORKRIVER_CASE_REGISTER";

pub fn register(args: &[String]) {
    let Some(register) = std::env::var_os(REGISTER) else { return };
    let Some(role) = args.get(1) else { return };
    let stop = match role.as_str() {
        "--host" => Path::new(args.last().unwrap()).parent().unwrap().parent().unwrap().join("end"),
        "--fake-harness" => PathBuf::from(std::env::var_os("FAKE_STOP").unwrap()),
        "--shape" => PathBuf::from(&args[3]),
        "--linger" => PathBuf::from(&args[2]),
        "--named" => Path::new(&args[2]).with_extension("stop"),
        // A daemon may be stopped (B2). It has no stop channel.
        "--daemon" => PathBuf::from("daemon"),
        _ => return,
    };
    let pid = std::process::id();
    let start = process::start(pid).unwrap();
    let name = PathBuf::from(register).join(format!("{pid}-{start}"));
    std::os::unix::fs::symlink(stop, name).expect("the runner still owns this case");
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
    for entry in fs::read_dir(&closed).unwrap() {
        let entry = entry.unwrap();
        let file = entry.file_name();
        let (pid, start) = file.to_str().unwrap().split_once('-').unwrap();
        let (pid, start) = (pid.parse().unwrap(), start.parse().unwrap());
        if !process::runs(&System, pid, start).unwrap() {
            continue;
        }
        let stop = fs::read_link(entry.path()).unwrap();
        if stop == Path::new("daemon") {
            workriver_sidecar::testing::signal_checked(pid, start, libc::SIGKILL);
        } else if stop.parent().unwrap().is_dir() {
            assert!(stop.starts_with(&root));
            fs::write(stop, "").unwrap();
        }
        left.push((pid, start));
    }
    // A child still before exec cannot register yet. Removing the marker
    // cancels it, even if the case had killed the daemon that forked it.
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        for marker in ["data.forked", "data.other-forked"] {
            let file = path.join(marker);
            if file.is_file() {
                fs::remove_file(file).unwrap();
            }
        }
    }
    let end = Instant::now() + READ_BACK;
    while left.iter().any(|&(p, s)| process::runs(&System, p, s).unwrap()) {
        assert!(Instant::now() < end, "could not end fixtures of {name}: {left:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
    dir.close().unwrap();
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
    c.start_x_held();
    let me = std::process::id();
    workriver_sidecar::testing::signal_checked(me, process::start(me).unwrap(), libc::SIGKILL);
    panic!("the case was not killed");
}
