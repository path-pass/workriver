//! The login shell's environment (client.md 3): the client is started from the Dock with
//! little of the user's, so what the core's commands need (above all PATH, which finds the
//! core) is asked of the account's login shell once, as the daemon asks it for a harness
//! (sidecar.md 2.1): the shell is run as a login shell with a command that prints the
//! environment between two marker lines, and only what is between both markers is taken,
//! within a bound of time and size. Nothing of workriver's is passed in or taken out.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// An environment: names and values, in order.
pub type Env = Vec<(OsString, OsString)>;

/// The whole read's bound (sidecar.md 2.1's).
pub const WITHIN: Duration = Duration::from_secs(5);
/// The most the shell may print.
const MOST: usize = 1024 * 1024;
const MARK: &str = "__workriver_env__";

/// Whether `name` is one of workriver's own variables, which no environment the client
/// builds carries on (client.md 3 and 4, check 6).
pub fn workrivers(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b"WORKRIVER_")
}

/// `env` with every `WORKRIVER_*` removed.
pub fn without_workrivers(env: impl IntoIterator<Item = (OsString, OsString)>) -> Env {
    env.into_iter().filter(|(k, _)| !workrivers(k)).collect()
}

/// The account's login shell: `$SHELL` of `own` when it is an absolute path, else the
/// account's entry in the system's user database, else `/bin/zsh`.
pub fn shell(own: &Env) -> PathBuf {
    if let Some((_, v)) = own.iter().find(|(k, _)| k == "SHELL") {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            return p;
        }
    }
    account_shell().unwrap_or_else(|| PathBuf::from("/bin/zsh"))
}

fn account_shell() -> Option<PathBuf> {
    // SAFETY: getpwuid returns a pointer into static storage or null; it is read at once on
    // this thread, which is the only one asking.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_shell.is_null() {
            return None;
        }
        let s = std::ffi::CStr::from_ptr((*pw).pw_shell).to_bytes();
        (!s.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(s)))
    }
}

/// The environment `shell` gives as a login shell, started with `own` (workriver's own
/// variables removed) in `home`, within `within`. An error says why nothing was taken.
pub fn environment(shell: &Path, own: &Env, home: &Path, within: Duration) -> Result<Env, String> {
    let script = format!("printf '\\n{MARK}\\n'; /usr/bin/env -0; printf '\\n{MARK}\\n'");
    let mut child = Command::new(shell)
        .args(["-l", "-c", &script])
        .env_clear()
        .envs(without_workrivers(own.iter().cloned()))
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", shell.display()))?;
    let mut out = child.stdout.take().expect("piped");
    let (tx, rx) = std::sync::mpsc::channel();
    // The reader stops at the bound's size; a process the shell left behind holding the output
    // open is not waited for.
    std::thread::spawn(move || {
        let mut got = Vec::new();
        let _ = (&mut out).take(MOST as u64 + 1).read_to_end(&mut got);
        let _ = tx.send(got);
    });
    let until = Instant::now() + within;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} did not answer within {} s", shell.display(), within.as_secs()));
            }
        }
    };
    let got = rx.recv_timeout(until.saturating_duration_since(Instant::now()).max(Duration::from_millis(100))).map_err(|_| format!("{} left its output open", shell.display()))?;
    if !status.success() {
        return Err(format!("{} ended with {status}", shell.display()));
    }
    if got.len() > MOST {
        return Err(format!("{} printed more than {MOST} bytes", shell.display()));
    }
    between_marks(&got).ok_or_else(|| format!("{} did not print its environment between both markers", shell.display()))
}

/// The environment printed by `env -0` between the two marker lines of `got`.
fn between_marks(got: &[u8]) -> Option<Env> {
    let mark = format!("\n{MARK}\n");
    let m = mark.as_bytes();
    let start = got.windows(m.len()).position(|w| w == m)? + m.len();
    let end = start + got[start..].windows(m.len()).rposition(|w| w == m)?;
    let body = &got[start..end];
    Some(
        body.split(|b| *b == 0)
            .filter(|e| !e.is_empty())
            .filter_map(|e| {
                let at = e.iter().position(|b| *b == b'=')?;
                (at > 0).then(|| (OsString::from_vec(e[..at].to_vec()), OsString::from_vec(e[at + 1..].to_vec())))
            })
            .collect(),
    )
}

/// The value of `name` in `env`.
pub fn get<'a>(env: &'a Env, name: &str) -> Option<&'a OsStr> {
    env.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_os_str())
}

/// The first file named `name` on `env`'s PATH that this account may run.
pub fn find(env: &Env, name: &str) -> Option<PathBuf> {
    let path = get(env, "PATH")?;
    std::env::split_paths(path).filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| runnable(p))
}

fn runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    #[test]
    fn only_what_is_between_both_markers_is_taken() {
        let got = b"motd\n\n__workriver_env__\nPATH=/a:/b\0X=1=2\0\n__workriver_env__\nbye";
        let e = between_marks(got).unwrap();
        assert_eq!(e, env(&[("PATH", "/a:/b"), ("X", "1=2")]));
        assert!(between_marks(b"\n__workriver_env__\nPATH=/a\0").is_none());
        assert!(between_marks(b"PATH=/a\0").is_none());
    }

    #[test]
    fn workrivers_variables_are_removed() {
        let e = without_workrivers(env(&[("PATH", "/a"), ("WORKRIVER_USER", "1"), ("WORKRIVER_TOKEN", "t"), ("WORKRIVERX", "k")]));
        assert_eq!(e, env(&[("PATH", "/a"), ("WORKRIVERX", "k")]));
    }

    #[test]
    fn a_login_shell_gives_its_environment_and_none_of_workrivers() {
        let dir = tempfile::tempdir().unwrap();
        let sh = dir.path().join("sh");
        // A login shell of the test's own: it sets what a profile would and runs the command.
        std::fs::write(&sh, "#!/bin/sh\nexport PATH=/login/bin:/usr/bin:/bin\nexport WORKRIVER_FROM_PROFILE=1\n[ \"$1\" = -l ] || exit 9\nexec /bin/sh -c \"$3\"\n").unwrap();
        std::fs::set_permissions(&sh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let own = env(&[("WORKRIVER_TOKEN", "agent"), ("KEEP", "own")]);
        let got = environment(&sh, &own, dir.path(), WITHIN).unwrap();
        assert_eq!(get(&got, "PATH").unwrap(), "/login/bin:/usr/bin:/bin");
        assert_eq!(get(&got, "KEEP").unwrap(), "own");
        assert!(get(&got, "WORKRIVER_TOKEN").is_none(), "nothing of workriver's is passed in");
        // What the profile sets of workriver's is in what it printed; the commands' builder
        // removes it (core.rs).
        assert_eq!(get(&got, "WORKRIVER_FROM_PROFILE").unwrap(), "1");
    }

    #[test]
    fn a_shell_that_hangs_is_not_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let sh = dir.path().join("sh");
        std::fs::write(&sh, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&sh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let t = Instant::now();
        assert!(environment(&sh, &Env::new(), dir.path(), Duration::from_millis(300)).is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
    }
}
