//! The login shell's environment (client.md 3): the client is started from the Dock with
//! little of the user's, so what the core's commands need (above all PATH, which finds the
//! core) is asked of the account's login shell once, as the daemon asks it for a harness
//! (sidecar.md 2.1): the shell is run as a login shell with a command that prints the
//! environment between two marker lines, and only what is between both markers is taken,
//! within a bound of time and size. Nothing of workriver's is passed in or taken out.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::pipe::{self, Cut, Reading};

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
/// variables removed) in `home`, all within `within`: the reading stops as soon as both
/// markers came (a process the profile left behind holding the output open is not waited
/// for), at most [`MOST`] bytes; then the shell's own exit, a success, by the same deadline.
/// On any failure the shell is ended and the pipe closed, and the error says why nothing was
/// taken.
pub fn environment(shell: &Path, own: &Env, home: &Path, within: Duration) -> Result<Env, String> {
    let until = Instant::now() + within;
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
    let ended = |child: &mut std::process::Child, why: String| {
        let _ = child.kill();
        let _ = child.wait();
        Err(why)
    };
    let Some(out) = child.stdout.take() else { return ended(&mut child, "no output".into()) };
    let mut pipes = [Reading::new(out, MOST)];
    match pipe::read(&mut pipes, until, |p| between_marks(&p[0].got).is_some()) {
        Ok(()) => {}
        Err(Cut::Late) => return ended(&mut child, format!("{} did not give its environment within {} s", shell.display(), within.as_secs())),
        Err(Cut::TooLong(_)) => return ended(&mut child, format!("{} printed more than {MOST} bytes", shell.display())),
        Err(Cut::Failed(e)) => return ended(&mut child, format!("{}: its output could not be read: {e}", shell.display())),
    }
    let [out] = pipes;
    let Some(env) = between_marks(&out.got) else { return ended(&mut child, format!("{} did not print its environment between both markers", shell.display())) };
    drop(out);
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(env),
            Ok(Some(s)) => return Err(format!("{} ended with {s}", shell.display())),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => return ended(&mut child, format!("{} did not end within {} s", shell.display(), within.as_secs())),
            Err(e) => return ended(&mut child, e.to_string()),
        }
    }
}

/// The environment printed by `env -0` between the two marker lines of `got`.
fn between_marks(got: &[u8]) -> Option<Env> {
    let mark = format!("\n{MARK}\n");
    let m = mark.as_bytes();
    let start = got.windows(m.len()).position(|w| w == m)? + m.len();
    // The closing marker follows the last entry's NUL: no value holds a NUL, so a value that
    // holds the marker's text cannot end the environment early.
    let closing = [b"\0".as_slice(), m].concat();
    let end = start + got[start..].windows(closing.len()).position(|w| w == closing.as_slice())? + 1;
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

/// What the search of the login shell's PATH found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    /// The first file named so, its links resolved, which the account may trust.
    Trusted(PathBuf),
    /// The first file named so is one another account could have replaced: its path (links
    /// resolved) and why. Nothing after it on the PATH is tried.
    Untrusted { path: PathBuf, why: String },
    /// None on the PATH.
    Missing,
}

/// The first file named `name` on `env`'s PATH (its absolute directories, in order): its links
/// resolved first, then trusted only when it and every directory above it belong to this
/// account or to the system and nobody else may write them (P2-7). A first one that fails that
/// is reported, not skipped.
pub fn find(env: &Env, name: &str) -> Found {
    let Some(path) = get(env, "PATH") else { return Found::Missing };
    for dir in std::env::split_paths(path).filter(|d| d.is_absolute()) {
        let candidate = dir.join(name);
        if std::fs::symlink_metadata(&candidate).is_err() {
            continue;
        }
        return match trusted(&candidate) {
            Ok(p) => Found::Trusted(p),
            Err((path, why)) => Found::Untrusted { path, why },
        };
    }
    Found::Missing
}

/// `p` with its links resolved, when the account may run it as itself: a regular file it may
/// run, and it and each directory from the root down owned by this account or by the system
/// (root), none writable by its group or by others. Else the path and why.
pub fn trusted(p: &Path) -> Result<PathBuf, (PathBuf, String)> {
    use std::os::unix::fs::MetadataExt;
    let real = std::fs::canonicalize(p).map_err(|e| (p.to_path_buf(), format!("its links cannot be resolved: {e}")))?;
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    let check = |q: &Path, what: &str| -> Result<std::fs::Metadata, String> {
        let m = std::fs::symlink_metadata(q).map_err(|e| format!("{} cannot be read: {e}", q.display()))?;
        if m.uid() != me && m.uid() != 0 {
            return Err(format!("{what} {} belongs to another account (uid {})", q.display(), m.uid()));
        }
        if m.mode() & 0o022 != 0 {
            return Err(format!("{what} {} may be written by others (mode {:o})", q.display(), m.mode() & 0o7777));
        }
        Ok(m)
    };
    let m = check(&real, "the file").map_err(|w| (real.clone(), w))?;
    if !m.is_file() || m.mode() & 0o100 == 0 {
        return Err((real.clone(), format!("{} is not a file this account may run", real.display())));
    }
    for dir in real.ancestors().skip(1) {
        check(dir, "the directory").map_err(|w| (real.clone(), w))?;
    }
    Ok(real)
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

    /// A profile that leaves a helper holding the shell's output open does not cost the
    /// environment: the reading stops at the second marker (P3-7).
    #[test]
    fn a_helper_holding_the_output_does_not_discard_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let sh = dir.path().join("sh");
        std::fs::write(&sh, "#!/bin/sh\nexport PATH=/login/bin:/usr/bin:/bin\n(sleep 30) &\nexec /bin/sh -c \"$3\"\n").unwrap();
        std::fs::set_permissions(&sh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let t = Instant::now();
        let got = environment(&sh, &Env::new(), dir.path(), WITHIN).unwrap();
        assert_eq!(get(&got, "PATH").unwrap(), "/login/bin:/usr/bin:/bin");
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    }

    /// The core is taken only from a file and directories this account or the system owns and
    /// nobody else may write, its links resolved; the first one named so that fails is said,
    /// never skipped for a later one (P2-7).
    #[test]
    fn only_a_core_nobody_else_may_change_is_taken() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        let mk = |name: &str| {
            let d = dir.path().join(name);
            std::fs::create_dir_all(&d).unwrap();
            mode(&d, 0o755);
            let f = d.join("core");
            std::fs::write(&f, "#!/bin/sh\n").unwrap();
            mode(&f, 0o755);
            (d, f)
        };
        let (good, good_file) = mk("good");
        let real = std::fs::canonicalize(&good_file).unwrap();
        let path = |dirs: &[&Path]| env(&[("PATH", &std::env::join_paths(dirs).unwrap().to_string_lossy())]);
        assert_eq!(find(&path(&[&good]), "core"), Found::Trusted(real.clone()));
        // A link is resolved, and what it points to is what is checked and run.
        let linked = dir.path().join("linked");
        std::fs::create_dir(&linked).unwrap();
        mode(&linked, 0o755);
        std::os::unix::fs::symlink(&good_file, linked.join("core")).unwrap();
        assert_eq!(find(&path(&[&linked]), "core"), Found::Trusted(real.clone()));
        // A directory others may write, first on the PATH: said, and the good one after it is
        // not tried.
        let (open_dir, _) = mk("open");
        mode(&open_dir, 0o777);
        match find(&path(&[&open_dir, &good]), "core") {
            Found::Untrusted { why, .. } => assert!(why.contains("may be written by others"), "{why}"),
            other => panic!("{other:?}"),
        }
        // A file its group may write.
        let (grp, grp_file) = mk("group");
        mode(&grp_file, 0o775);
        assert!(matches!(find(&path(&[&grp]), "core"), Found::Untrusted { .. }));
        // A file it may not run.
        let (plain, plain_file) = mk("plain");
        mode(&plain_file, 0o644);
        assert!(matches!(find(&path(&[&plain]), "core"), Found::Untrusted { .. }));
        // A link into a directory others may write.
        let via = dir.path().join("via");
        std::fs::create_dir(&via).unwrap();
        mode(&via, 0o755);
        std::os::unix::fs::symlink(open_dir.join("core"), via.join("core")).unwrap();
        assert!(matches!(find(&path(&[&via]), "core"), Found::Untrusted { .. }));
        assert_eq!(find(&path(&[&dir.path().join("none")]), "core"), Found::Missing);
        mode(&open_dir, 0o755);
    }
}
