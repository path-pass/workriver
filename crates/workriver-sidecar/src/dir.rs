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
    /// The data directory's (2.1): made with mode 700 if it is not there; one that is there
    /// is used only when it is a directory (not a link) of this account with no group or
    /// other permission bit, whatever the owner's bits. Nothing is changed in it.
    Check,
    /// An instance directory as the daemon makes it (2.2): made with mode 700 if it is not
    /// there, opened without following a link, and used only if it is a directory of this
    /// account; its mode made 700 through that handle, which is given back.
    Repair,
    /// An instance directory as its lock finds it (2.3): there, a directory (not a link) of
    /// this account with mode 700 exactly. Nothing is made or changed.
    Exact,
}

/// The directory at `path` under `policy`: why not, when it is refused. Only
/// [`Policy::Repair`] gives back the directory's handle. Nothing is changed in a path that
/// is not a directory of this account.
pub fn private(path: &Path, policy: Policy) -> Result<Option<File>, String> {
    if policy != Policy::Exact {
        match DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{} cannot be made: {e}", path.display())),
        }
    }
    // SAFETY: geteuid has no arguments or failure mode.
    let me = unsafe { libc::geteuid() };
    if policy == Policy::Repair {
        let d = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| format!("{} is not a directory that can be opened as itself (a link is not followed): {e}", path.display()))?;
        let m = d.metadata().map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        if !m.is_dir() || m.uid() != me {
            return Err(format!("{} is not a directory of this account", path.display()));
        }
        if m.mode() & 0o777 != 0o700 {
            d.set_permissions(std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("{} cannot be made private: {e}", path.display()))?;
        }
        return Ok(Some(d));
    }
    // Not opened: a directory of this account the owner may not read is still one (Check).
    let m = std::fs::symlink_metadata(path).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    let mine = m.is_dir() && m.uid() == me;
    match policy {
        Policy::Check if !mine || m.mode() & 0o077 != 0 => Err(format!(
            "{} must be a directory of this account that only it may enter (owner {}, mode {:o}): fix it with `chmod 700` if it is yours",
            path.display(),
            m.uid(),
            m.mode() & 0o7777
        )),
        Policy::Exact if !mine || m.mode() & 0o777 != 0o700 => Err(format!("{} must be a directory of this account with mode 700", path.display())),
        _ => Ok(None),
    }
}
