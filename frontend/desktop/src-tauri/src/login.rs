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
    /// The first file named so, as named on the PATH, and what it is with its links resolved,
    /// which the account may trust.
    Trusted { named: PathBuf, real: PathBuf },
    /// The first file named so is one another account could have replaced: its path (links
    /// resolved) and why. Nothing after it on the PATH is tried.
    Untrusted { path: PathBuf, why: String },
    /// None on the PATH.
    Missing,
}

/// The first file named `name` on `env`'s PATH (its absolute directories, in order): its links
/// resolved first, then [`trusted`]. A first one that fails that is reported, not skipped.
pub fn find(env: &Env, name: &str) -> Found {
    let Some(path) = get(env, "PATH") else { return Found::Missing };
    for dir in std::env::split_paths(path).filter(|d| d.is_absolute()) {
        let candidate = dir.join(name);
        if std::fs::symlink_metadata(&candidate).is_err() {
            continue;
        }
        return match trusted(&candidate) {
            Ok(c) => Found::Trusted { named: candidate, real: c.path },
            Err((path, why)) => Found::Untrusted { path, why },
        };
    }
    Found::Missing
}

/// Who besides root the client takes to have the right to replace the core: the account, and
/// the system's administrators' group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trust {
    /// The account.
    pub me: u32,
    /// The group `admin`, looked up (`None` when the system has none).
    pub admin: Option<u32>,
}

impl Trust {
    /// This account, and this system's `admin` group.
    pub fn here() -> Trust {
        // SAFETY: getuid cannot fail.
        Trust { me: unsafe { libc::getuid() }, admin: admin_group() }
    }
}

/// The system's administrators' group (`admin`, gid 80 on a Mac), looked up by its name.
pub fn admin_group() -> Option<u32> {
    let mut g: libc::group = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut out: *mut libc::group = std::ptr::null_mut();
    // SAFETY: the buffers are ours and live for the call; the result is read before they go.
    let r = unsafe { libc::getgrnam_r(c"admin".as_ptr(), &mut g, buf.as_mut_ptr(), buf.len(), &mut out) };
    (r == 0 && !out.is_null()).then_some(g.gr_gid)
}

/// What [`trusted`] found: the file to run, its links resolved, and its identity (device and
/// inode) as checked, so that a command runs the file that was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
}

/// `p` with its links resolved, when the account may run it as itself: [`trusted_by`] this
/// account and this system's administrators.
pub fn trusted(p: &Path) -> Result<Checked, (PathBuf, String)> {
    trusted_by(p, Trust::here())
}

/// `p` with its links resolved, when only the account, root or an administrator could have
/// replaced it (P2-3, P2-5): a regular file the account may run, and it and each directory from
/// the root down owned by the account or by root; written by nobody else, by its mode (its
/// group's write only when the group is `admin`: Homebrew makes its Cellar and bin so, and an
/// administrator can already replace anything; never everyone's) and by its extended ACL (no
/// entry that allows writing or deleting to anyone but the account, root or `admin`; an ACL
/// that cannot be read refuses). Else the path and why.
pub fn trusted_by(p: &Path, t: Trust) -> Result<Checked, (PathBuf, String)> {
    use std::os::unix::fs::MetadataExt;
    let real = std::fs::canonicalize(p).map_err(|e| (p.to_path_buf(), format!("its links cannot be resolved: {e}")))?;
    let check = |q: &Path, what: &str| -> Result<std::fs::Metadata, String> {
        let m = std::fs::symlink_metadata(q).map_err(|e| format!("{} cannot be read: {e}", q.display()))?;
        if m.uid() != t.me && m.uid() != 0 {
            return Err(format!("{what} {} belongs to another account (uid {})", q.display(), m.uid()));
        }
        if m.mode() & 0o002 != 0 {
            return Err(format!("{what} {} may be written by everyone (mode {:o})", q.display(), m.mode() & 0o7777));
        }
        if m.mode() & 0o020 != 0 && t.admin != Some(m.gid()) {
            return Err(format!("{what} {} may be written by its group (gid {}), which is not the administrators' (mode {:o})", q.display(), m.gid(), m.mode() & 0o7777));
        }
        acl::none_lets_others_write(q, t).map_err(|w| format!("{what} {}: {w}", q.display()))?;
        Ok(m)
    };
    let m = check(&real, "the file").map_err(|w| (real.clone(), w))?;
    if !m.is_file() || m.mode() & 0o100 == 0 {
        return Err((real.clone(), format!("{} is not a file this account may run", real.display())));
    }
    for dir in real.ancestors().skip(1) {
        check(dir, "the directory").map_err(|w| (real.clone(), w))?;
    }
    Ok(Checked { dev: m.dev(), ino: m.ino(), path: real })
}

/// A file's extended ACL (macOS's own, beside its mode bits), read without following a link.
mod acl {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::Trust;

    const ACL_TYPE_EXTENDED: c_int = 0x100;
    const ACL_FIRST_ENTRY: c_int = 0;
    const ACL_NEXT_ENTRY: c_int = -1;
    const ACL_EXTENDED_ALLOW: c_int = 1;
    const ID_TYPE_UID: c_int = 0;
    const ID_TYPE_GID: c_int = 1;
    /// What lets a holder replace a file or a directory's entries: write (a directory's add a
    /// file), append (add a directory), delete, delete a child, and change the ACL or the owner.
    const WRITES: [(c_int, &str); 6] = [(1 << 2, "write"), (1 << 5, "append"), (1 << 4, "delete"), (1 << 6, "delete_child"), (1 << 12, "writesecurity"), (1 << 13, "chown")];

    unsafe extern "C" {
        fn acl_get_link_np(path: *const c_char, kind: c_int) -> *mut c_void;
        fn acl_get_entry(acl: *mut c_void, id: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_int) -> c_int;
        fn acl_get_permset(entry: *mut c_void, set: *mut *mut c_void) -> c_int;
        fn acl_get_perm_np(set: *mut c_void, perm: c_int) -> c_int;
        fn acl_get_qualifier(entry: *mut c_void) -> *mut c_void;
        fn acl_free(obj: *mut c_void) -> c_int;
        fn mbr_uuid_to_id(uuid: *const u8, id: *mut libc::id_t, kind: *mut c_int) -> c_int;
    }

    /// Frees what the ACL functions gave when it goes.
    struct Owned(*mut c_void);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: a pointer the ACL functions gave, freed once.
            unsafe { acl_free(self.0) };
        }
    }

    /// Whether no entry of `p`'s ACL allows writing or deleting to anyone but the account, root
    /// or the administrators' group. No ACL is none; an ACL that cannot be read, or an entry whose
    /// holder cannot be named, refuses.
    pub fn none_lets_others_write(p: &Path, t: Trust) -> Result<(), String> {
        let c = CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: a valid path; the result is freed by `Owned`.
        let acl = unsafe { acl_get_link_np(c.as_ptr(), ACL_TYPE_EXTENDED) };
        if acl.is_null() {
            let e = std::io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(libc::ENOENT) => Ok(()),
                _ => Err(format!("its ACL cannot be read ({e})")),
            };
        }
        let acl = Owned(acl);
        let mut entry: *mut c_void = std::ptr::null_mut();
        let mut which = ACL_FIRST_ENTRY;
        // SAFETY: `acl` is live; each entry, permission set and qualifier is read while it is.
        unsafe {
            while acl_get_entry(acl.0, which, &mut entry) == 0 {
                which = ACL_NEXT_ENTRY;
                let mut tag: c_int = 0;
                if acl_get_tag_type(entry, &mut tag) != 0 {
                    return Err("an entry of its ACL cannot be read".into());
                }
                if tag != ACL_EXTENDED_ALLOW {
                    continue;
                }
                let mut set: *mut c_void = std::ptr::null_mut();
                if acl_get_permset(entry, &mut set) != 0 {
                    return Err("an entry of its ACL cannot be read".into());
                }
                let granted: Vec<&str> = WRITES.iter().filter(|(bit, _)| acl_get_perm_np(set, *bit) == 1).map(|(_, name)| *name).collect();
                if granted.is_empty() {
                    continue;
                }
                let q = acl_get_qualifier(entry);
                if q.is_null() {
                    return Err("an entry of its ACL names no holder".into());
                }
                let q = Owned(q);
                let (mut id, mut kind): (libc::id_t, c_int) = (0, -1);
                let named = mbr_uuid_to_id(q.0 as *const u8, &mut id, &mut kind) == 0;
                let trusted = named && ((kind == ID_TYPE_UID && (id == t.me || id == 0)) || (kind == ID_TYPE_GID && t.admin == Some(id)));
                if !trusted {
                    let who = if !named { "a holder that cannot be named".to_string() } else if kind == ID_TYPE_UID { format!("uid {id}") } else { format!("gid {id}") };
                    return Err(format!("its ACL lets {who} {}", granted.join(", ")));
                }
            }
        }
        Ok(())
    }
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
        assert_eq!(find(&path(&[&good]), "core"), Found::Trusted { named: good.join("core"), real: real.clone() });
        // A link is resolved, and what it points to is what is checked and run.
        let linked = dir.path().join("linked");
        std::fs::create_dir(&linked).unwrap();
        mode(&linked, 0o755);
        std::os::unix::fs::symlink(&good_file, linked.join("core")).unwrap();
        assert_eq!(find(&path(&[&linked]), "core"), Found::Trusted { named: linked.join("core"), real: real.clone() });
        // A directory others may write, first on the PATH: said, and the good one after it is
        // not tried.
        let (open_dir, _) = mk("open");
        mode(&open_dir, 0o777);
        match find(&path(&[&open_dir, &good]), "core") {
            Found::Untrusted { why, .. } => assert!(why.contains("may be written by everyone"), "{why}"),
            other => panic!("{other:?}"),
        }
        // A file its group (not the administrators') may write.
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

    /// Homebrew's layout: the Cellar and bin group-writable by `admin` (0775), the account's
    /// own. Accepted when the group is the administrators'; refused when it is another group, or
    /// when everyone may write (P2-5).
    #[test]
    fn a_cellar_its_administrators_may_write_is_trusted() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let mode = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        let cellar = dir.path().join("Cellar");
        let bin = cellar.join("workriver/1/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for d in [cellar.clone(), cellar.join("workriver"), cellar.join("workriver/1"), bin.clone()] {
            mode(&d, 0o755);
        }
        let exe = bin.join("core");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        mode(&exe, 0o755);
        // The group the test's files have stands for `admin`.
        let group = std::fs::metadata(&cellar).unwrap().gid();
        let me = unsafe { libc::getuid() };
        let admins = Trust { me, admin: Some(group) };
        let others = Trust { me, admin: Some(group.wrapping_add(1)) };
        assert!(trusted_by(&exe, admins).is_ok());
        mode(&cellar, 0o775);
        assert!(trusted_by(&exe, admins).is_ok(), "the administrators' group may write the Cellar");
        let (_, why) = trusted_by(&exe, others).unwrap_err();
        assert!(why.contains("its group"), "{why}");
        let (_, why) = trusted_by(&exe, Trust { me, admin: None }).unwrap_err();
        assert!(why.contains("its group"), "{why}");
        mode(&cellar, 0o777);
        let (_, why) = trusted_by(&exe, admins).unwrap_err();
        assert!(why.contains("everyone"), "{why}");
        mode(&cellar, 0o755);
        mode(&exe, 0o775);
        assert!(trusted_by(&exe, admins).is_ok(), "the file too");
        mode(&exe, 0o757);
        assert!(trusted_by(&exe, admins).is_err());
    }

    /// An extended ACL that lets another account write or delete is refused, on the file and
    /// on a directory above it; one that only denies, or only lets read, is not (P2-3).
    #[test]
    fn an_acl_that_lets_another_account_write_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("bin");
        std::fs::create_dir(&d).unwrap();
        std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let exe = d.join("core");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let acl = |p: &Path, args: &[&str]| {
            let out = Command::new("/bin/chmod").args(args).arg(p).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        };
        assert!(trusted(&exe).is_ok());
        acl(&exe, &["+a", "user:nobody deny write"]);
        acl(&exe, &["+a", "user:nobody allow read"]);
        assert!(trusted(&exe).is_ok(), "denying, and letting read, give nothing");
        acl(&exe, &["+a", "user:nobody allow write"]);
        let (_, why) = trusted(&exe).unwrap_err();
        assert!(why.contains("ACL"), "{why}");
        acl(&exe, &["-N"]);
        assert!(trusted(&exe).is_ok());
        acl(&d, &["+a", "group:everyone allow delete_child"]);
        let (_, why) = trusted(&exe).unwrap_err();
        assert!(why.contains("ACL") && why.contains("bin"), "{why}");
        acl(&d, &["-N"]);
        assert!(trusted(&exe).is_ok());
    }

    #[test]
    fn the_administrators_group_is_looked_up() {
        assert_eq!(admin_group(), Some(80), "a Mac's admin group");
    }
}
