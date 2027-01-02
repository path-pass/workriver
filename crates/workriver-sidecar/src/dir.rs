//! A directory that is this account's alone: the one check of it, for the daemon's data
//! directory (sidecar.md 2.1), an instance directory the daemon makes (2.2) and an instance
//! directory its lock is taken in (2.3). Each place keeps the policy it had before the three
//! copies became this function.

use std::fs::{DirBuilder, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// What is asked of the directory, and what is done to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// The data directory's (2.1): made with mode 700 if requested; one that is there
    /// is used only when it is a directory (not a link) of this account with no group or
    /// other permission bit, whatever the owner's bits. Nothing is changed in it.
    Check { create: bool },
    /// An instance directory as the daemon makes it (2.2): made with mode 700 if it is not
    /// there, opened without following a link, and used only if it is a directory of this
    /// account; its mode made 700 through that handle, which is given back.
    Repair,
    /// An instance directory as its lock finds it (2.3): there, a directory (not a link) of
    /// this account with mode 700 exactly. Nothing is made or changed.
    Exact,
}

/// Why a directory is refused.
#[derive(Debug)]
pub enum Refused {
    /// Its metadata could not be read ([`Policy::Check`], [`Policy::Exact`]): the system's
    /// error as it came, for the caller to say in its own words.
    Unread(std::io::Error),
    /// Anything else, with why.
    Other(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Unread(e) => e.fmt(f),
            Refused::Other(why) => f.write_str(why),
        }
    }
}

/// The directory at `path` under `policy`: why not, when it is refused. Only
/// [`Policy::Repair`] gives back the directory's handle. Nothing is changed in a path that
/// is not a directory of this account.
pub fn private(path: &Path, policy: Policy) -> Result<Option<File>, Refused> {
    // A trailing slash makes even symlink_metadata follow a final link.
    let path = path.components().as_path();
    if matches!(policy, Policy::Check { create: true } | Policy::Repair) {
        match DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Refused::Other(format!("{} cannot be made: {e}", path.display()))),
        }
    }
    // SAFETY: geteuid has no arguments or failure mode.
    let me = unsafe { libc::geteuid() };
    if policy == Policy::Repair {
        let d = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| Refused::Other(format!("{} is not a directory that can be opened as itself (a link is not followed): {e}", path.display())))?;
        let m = d.metadata().map_err(|e| Refused::Other(format!("{} cannot be read: {e}", path.display())))?;
        if !m.is_dir() || m.uid() != me {
            return Err(Refused::Other(format!("{} is not a directory of this account", path.display())));
        }
        if m.mode() & 0o777 != 0o700 {
            d.set_permissions(std::fs::Permissions::from_mode(0o700)).map_err(|e| Refused::Other(format!("{} cannot be made private: {e}", path.display())))?;
        }
        return Ok(Some(d));
    }
    // Not opened: a directory of this account the owner may not read is still one (Check).
    let m = std::fs::symlink_metadata(path).map_err(Refused::Unread)?;
    let mine = m.is_dir() && m.uid() == me;
    match policy {
        Policy::Check { .. } => alone(path, &m).map(|()| None),
        Policy::Exact if !mine || m.mode() & 0o777 != 0o700 => Err(Refused::Other(format!("{} must be a directory of this account with mode 700", path.display()))),
        _ => Ok(None),
    }
}

/// The rule of [`Policy::Check`] on what `m` says of `path`.
fn alone(path: &Path, m: &std::fs::Metadata) -> Result<(), Refused> {
    // SAFETY: geteuid has no arguments or failure mode.
    if m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0 {
        return Ok(());
    }
    Err(Refused::Other(format!(
        "{} must be a directory of this account that only it may enter (owner {}, mode {:o}): fix it with `chmod 700` if it is yours",
        path.display(),
        m.uid(),
        m.mode() & 0o7777
    )))
}

/// The directory at `path` under the rule of [`Policy::Check`], opened without following a link:
/// what is in it is then reached from the handle, whatever the path names later. Nothing is made
/// or changed.
pub fn open(path: &Path) -> Result<File, Refused> {
    let path = path.components().as_path();
    let d = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NONBLOCK).open(path).map_err(|e| match e.raw_os_error() {
        Some(libc::ELOOP | libc::ENOTDIR) => Refused::Other(format!("{} is not a directory (a link is not followed)", path.display())),
        _ => Refused::Unread(e),
    })?;
    alone(path, &d.metadata().map_err(Refused::Unread)?)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_opened_only_when_it_is_this_accounts_alone() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("dir");
        assert!(matches!(open(&dir), Err(Refused::Unread(e)) if e.kind() == std::io::ErrorKind::NotFound));
        private(&dir, Policy::Repair).unwrap();
        assert!(open(&dir).unwrap().metadata().unwrap().is_dir());
        for mode in [0o750, 0o701, 0o722] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(matches!(open(&dir), Err(Refused::Other(_))), "{mode:o}");
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let file = root.path().join("file");
        std::fs::write(&file, "").unwrap();
        for other in [link.join(""), link, file] {
            assert!(matches!(open(&other), Err(Refused::Other(_))), "{}", other.display());
        }
    }

    #[test]
    fn every_policy_refuses_a_link_even_with_a_trailing_slash_or_dot() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("dir");
        private(&dir, Policy::Repair).unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        for policy in [Policy::Check { create: true }, Policy::Exact, Policy::Repair] {
            for path in [link.join(""), link.join(".")] {
                assert!(private(&path, policy).is_err(), "{policy:?} followed {}", path.display());
            }
        }
    }
}
