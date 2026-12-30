//! The terminal's shell without a window (client.md 4, checks 4, 6 and 8): a real pty with a
//! shell of the test's own (its home, `ZDOTDIR` and `HISTFILE` the test's; the account's login
//! shell only where it is named), and real processes. Nothing of the user's is read or written.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod common;

use workriver_desktop::pty::{Env, Cells, GRACE, Left, Ptys, environment};

const SIZE: Cells = Cells { cols: 80, rows: 24 };

fn own(home: &Path, shell: Option<&str>) -> Env {
    let mut e: Vec<(&str, &std::ffi::OsStr)> = vec![
        ("HOME", home.as_os_str()),
        ("ZDOTDIR", home.as_os_str()),
        ("PATH", "/usr/bin:/bin".as_ref()),
        ("WORKRIVER_USER", "1".as_ref()),
        ("WORKRIVER_TOKEN", "fixture".as_ref()),
    ];
    if let Some(s) = shell {
        e.push(("SHELL", s.as_ref()));
    }
    e.into_iter().map(|(k, v)| (k.into(), v.into())).collect()
}

/// A home with a zsh profile that sets a known prompt and nothing else.
fn home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".zshrc"), "PROMPT='wr> '\nunsetopt PROMPT_SP\n").unwrap();
    home
}

/// What the document does: a number asked for, then the shell opened under it.
fn start(p: &Ptys, env: &Env, home: &Path) -> (u64, u32) {
    let n = p.ask();
    let pid = p.open(n, env, home, SIZE).unwrap().pid;
    (n, pid)
}

/// Reads shell `n`'s output until it shows `want`; what it showed.
fn read_until(p: &Ptys, n: u64, want: &str) -> String {
    let until = Instant::now() + Duration::from_secs(10);
    let mut seen = String::new();
    while !seen.contains(want) {
        assert!(Instant::now() < until, "{want:?} did not come; seen {seen:?}");
        match p.read(n).unwrap() {
            Some(b) => seen.push_str(&String::from_utf8_lossy(&b)),
            None => panic!("the output ended before {want:?}; seen {seen:?}"),
        }
    }
    seen
}

/// Whether `pid` is there at all, a zombie included.
fn there(pid: u32) -> bool {
    let out = std::process::Command::new("/bin/ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    !String::from_utf8_lossy(&out.stdout).trim().is_empty()
}

fn until(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now() + limit;
    while Instant::now() < t {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    f()
}

#[test]
fn numbered_replacement_preserves_the_new_pty_and_rejects_all_old_operations() {
    let home = home();
    let env = own(home.path(), Some("/bin/zsh"));
    let p = Ptys::default();
    let (first, first_pid) = start(&p, &env, home.path());
    read_until(&p, first, "wr> ");
    let (second, _) = start(&p, &env, home.path());
    read_until(&p, second, "wr> ");
    assert_ne!(first, second);
    assert!(!there(first_pid), "opening ended and reaped the shell before");
    assert!(p.write(first, b"x").is_err());
    assert!(p.resize(first, SIZE).is_err());
    assert!(p.close(first).is_err());
    assert!(p.read(first).is_err(), "nor is its output anyone's");
    assert!(p.resize(second, SIZE).is_ok());
    assert_eq!(p.close(second), Ok(Left::default()));
    assert!(p.current().is_none());
}

/// A shell that ended by itself is reaped and retired at once: no number of it is anyone's.
#[test]
fn a_naturally_reaped_shell_should_no_longer_be_current() {
    let home = tempfile::tempdir().unwrap();
    let p = Ptys::default();
    let (id, pid) = start(&p, &own(home.path(), Some("/usr/bin/true")), home.path());
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        // Signal zero only asks whether the test's own child exists.
        if unsafe { libc::kill(pid as i32, 0) } == -1 {
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
            break;
        }
        assert!(Instant::now() < deadline, "child was not reaped");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_ne!(p.current(), Some(id), "already reaped shell still registered");
    assert!(p.close(id).is_err(), "nothing to close, and nothing signalled");
    assert_eq!(p.read(id), Ok(None), "its document reads its end");
}

#[test]
fn each_single_locale_is_preserved_and_workriver_names_are_removed() {
    for locale in ["LANG", "LC_CTYPE", "LC_ALL"] {
        let mut env = own(Path::new("/tmp"), Some("/bin/zsh"));
        env.push((locale.into(), "C".into()));
        let got = environment(&env);
        assert!(got.contains(&(locale.into(), "C".into())));
        assert!(!got.iter().any(|(k, _)| k.to_string_lossy().starts_with("WORKRIVER_")));
        assert_eq!(got.iter().filter(|(k, _)| k == "LC_CTYPE").count(), usize::from(locale == "LC_CTYPE"));
    }
}

/// A foreground job that records the hang-up and goes on for 5 s, as one cleaning up would.
fn hup_handling_job(home: &Path) -> std::path::PathBuf {
    let job = home.join("job");
    std::fs::write(&job, "#!/usr/bin/perl\nuse strict;\nmy $dir = $ENV{HOME};\nsub mark { my ($name) = @_; open my $f, '>', \"$dir/$name\" or die $!; print $f \"$$\"; close $f; }\n$SIG{HUP} = sub { mark('hup') };\nmark('ready');\nfor (1..100) { select undef, undef, undef, 0.05; }\nmark('finished');\n").unwrap();
    std::fs::set_permissions(&job, std::fs::Permissions::from_mode(0o700)).unwrap();
    job
}

fn ready(home: &Path) -> i32 {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(pid) = std::fs::read_to_string(home.join("ready")).ok().and_then(|s| s.parse().ok()) {
            return pid;
        }
        assert!(Instant::now() < until, "test job did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Closing waits for the terminal's session within its bound, and ends the job in the
/// terminal's foreground that handled the hang-up and stayed, through the terminal.
#[test]
fn close_waits_for_a_foreground_job_that_handles_hangup_for_cleanup() {
    let home = home();
    hup_handling_job(home.path());
    let p = Ptys::default();
    let (id, shell) = start(&p, &own(home.path(), Some("/bin/zsh")), home.path());
    read_until(&p, id, "wr> ");
    p.write(id, b"\"$HOME/job\"\r").unwrap();
    let job_pid = ready(home.path());
    let t = Instant::now();
    let left = p.close(id).unwrap();
    let took = t.elapsed();
    assert!(home.path().join("hup").is_file(), "the job got the hang-up first");
    assert_eq!(left, Left::default(), "nothing was left");
    assert!(took < GRACE + Duration::from_millis(700), "within its bound: {took:?}");
    let settled = Instant::now() + Duration::from_millis(250);
    std::thread::sleep(settled.saturating_duration_since(Instant::now()));
    // No signals other than signal zero to observe our child.
    assert!(unsafe { libc::kill(job_pid, 0) } != 0, "foreground job survived close and its grace period");
    assert!(!there(shell), "the shell was reaped");
    assert!(!home.path().join("finished").exists());
}

/// Check 8: a hang-up ends a shell at its prompt, and a shell and its ordinary foreground job,
/// at once and without the kill after the bound; the shell is reaped.
#[test]
fn closing_hangs_up_the_shell_and_its_job_and_reaps_them() {
    let home = home();
    let p = Ptys::default();
    let env = own(home.path(), Some("/bin/zsh"));
    let (id, shell) = start(&p, &env, home.path());
    read_until(&p, id, "wr> ");
    p.write(id, b"stty size; echo at-$(pwd -P); echo done-1\r").unwrap();
    read_until(&p, id, &format!("at-{}\r\ndone-1\r\n", home.path().canonicalize().unwrap().display()));
    p.resize(id, Cells { cols: 100, rows: 30 }).unwrap();
    p.write(id, b"echo size-$(stty size)\r").unwrap();
    read_until(&p, id, "size-30 100");
    p.write(id, b"sleep 4567\r").unwrap();
    let job = {
        let mut j = None;
        assert!(until(Duration::from_secs(5), || {
            let out = std::process::Command::new("/usr/bin/pgrep").args(["-P", &shell.to_string(), "-f", "^sleep 4567$"]).output().unwrap();
            j = String::from_utf8_lossy(&out.stdout).lines().next().and_then(|l| l.trim().parse::<u32>().ok());
            j.is_some()
        }));
        j.unwrap()
    };
    let t = Instant::now();
    assert_eq!(p.close(id), Ok(Left::default()));
    assert!(t.elapsed() < GRACE, "the hang-up ended them, not the kill after it: {:?}", t.elapsed());
    assert!(!there(shell) && !there(job), "the shell and its job are gone, reaped");
    assert!(p.write(id, b"x").is_err());
    // A shell at its prompt, with no job: its own hang-up ends it.
    let (id, shell) = start(&p, &env, home.path());
    read_until(&p, id, "wr> ");
    let t = Instant::now();
    assert_eq!(p.close(id), Ok(Left::default()));
    assert!(t.elapsed() < GRACE, "the hang-up ended the shell at its prompt: {:?}", t.elapsed());
    assert!(!there(shell));
}

/// An open that finishes after its number was closed, forgotten or replaced makes no
/// shell that stays: whichever comes first, no shell is left and nothing is current.
#[test]
fn an_open_racing_a_close_or_a_forget_leaves_no_shell() {
    let home = home();
    let env = Arc::new(own(home.path(), Some("/bin/zsh")));
    let p = Arc::new(Ptys::default());
    // Asked for, then closed before its open ran: the open makes nothing.
    let n = p.ask();
    assert!(p.close(n).is_err(), "nothing to close yet");
    assert!(p.open(n, &env, home.path(), SIZE).is_err(), "no longer wanted");
    assert_eq!(p.read(n), Ok(None));
    // Asked for twice: only the last is made.
    let a = p.ask();
    let b = p.ask();
    assert!(p.open(a, &env, home.path(), SIZE).is_err());
    let pid = p.open(b, &env, home.path(), SIZE).unwrap().pid;
    assert_eq!(p.current(), Some(b));
    assert!(p.close(b).unwrap().nothing());
    assert!(!there(pid));
    for round in 0..12 {
        let n = p.ask();
        let (q, e, h) = (Arc::clone(&p), Arc::clone(&env), home.path().to_path_buf());
        let opener = std::thread::spawn(move || q.open(n, &e, &h, SIZE));
        if round % 3 == 1 {
            std::thread::sleep(Duration::from_millis(round as u64));
        }
        if round % 2 == 0 {
            let last = p.forget();
            p.end_up_to(last);
        } else {
            let _ = p.close(n);
        }
        let opened = opener.join().unwrap();
        // The close or the forget came first (the open made nothing) or after it (and ended
        // the shell it made): either way nothing is left.
        if let Ok(pid) = opened.map(|o| o.pid) {
            assert!(until(Duration::from_secs(3), || !there(pid)), "round {round}: the shell {pid} ended");
        }
        assert_eq!(p.current(), None, "round {round}");
    }
}

/// The shell's environment as it was given is the client's own less workriver's, with
/// the three the client sets, and `SHELL`, which the pty library sets to the program it runs,
/// when the client had none: the account's login shell, from the system's user database.
/// Started as a login shell. The account's is zsh or bash: the first file of the user's that
/// either reads writes down what it was given. bash is run here whatever the account has.
#[test]
fn without_shell_of_its_own_the_account_shell_runs_and_names_itself() {
    for own_shell in [None, Some("/bin/bash")] {
        let shell = own_shell.map_or_else(common::account_shell, String::from);
        let base = shell.rsplit('/').next().unwrap().to_string();
        assert!(["zsh", "bash"].contains(&base.as_str()), "this check reads what zsh or bash was given; the account's shell is {shell}");
        let home = home();
        for first in [".zshenv", ".bash_profile"] {
            std::fs::write(home.path().join(first), common::DUMP_ENV).unwrap();
        }
        let env = own(home.path(), own_shell);
        let p = Ptys::default();
        let (id, pid) = start(&p, &env, home.path());
        assert_eq!(common::exec_of(pid, "-"), [format!("-{base}")], "a login shell");
        assert!(until(Duration::from_secs(10), || home.path().join("given-env").is_file()));
        std::thread::sleep(Duration::from_millis(200));
        let given = common::given_env(home.path(), false);
        let names: Vec<&str> = given.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, ["COLORTERM", "HOME", "LC_CTYPE", "PATH", "SHELL", "TERM", "ZDOTDIR"], "{given:?}");
        assert!(given.contains(&("SHELL".into(), shell.clone())), "SHELL names the shell {shell}: {given:?}");
        p.close(id).unwrap();
    }
}
