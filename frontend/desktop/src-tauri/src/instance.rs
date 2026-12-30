//! One client per account (client.md 2), by the framework's single-instance plugin. On macOS the
//! plugin meets a second start at a socket whose path is fixed, `/tmp/<identifier>_si.sock`
//! (2.5.5, `platform_impl/macos.rs`): any account can make that file first, and the client would
//! then hand its directory and arguments to that account's program and end without a word.
//!
//! So the identifier the plugin is given names a file inside a directory of this account's own in
//! `/tmp`, which nobody else may enter, and which nobody else can remove or replace there (`/tmp`
//! is sticky). When that directory is not this account's alone, the plugin is not used: the
//! client starts, says so, and a second start is a second window.

use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;

use crate::IDENTIFIER;

/// Where the plugin puts its socket.
pub const TMP: &str = "/tmp";

/// The directory's name for account `uid`, as the plugin spells an identifier: a dot or a hyphen
/// would become an underscore in the socket's path, and not in the directory's.
#[cfg_attr(feature = "test-hooks", allow(dead_code))]
pub fn name(uid: u32) -> String {
    format!("{}_{uid}", IDENTIFIER.replace(['.', '-'], "_"))
}

/// The identifier to give the plugin so that its socket is in the directory `name` of `tmp`,
/// made this account's alone; or why it cannot be.
pub fn identifier(tmp: &Path, name: &str) -> Result<String, String> {
    let dir = tmp.join(name);
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(format!("{} cannot be made: {e}", dir.display())),
        _ => {}
    }
    let m = std::fs::symlink_metadata(&dir).map_err(|e| format!("{} cannot be read: {e}", dir.display()))?;
    // SAFETY: always succeeds.
    if owned(m.uid(), m.mode(), m.is_dir(), unsafe { libc::getuid() }) { Ok(format!("{name}/client")) } else { Err(format!("{} is not this account's alone", dir.display())) }
}

/// Whether what is at the path is a directory of `me` that nobody else may enter.
fn owned(owner: u32, mode: u32, dir: bool, me: u32) -> bool {
    dir && owner == me && mode & 0o077 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(p: &Path) -> u32 {
        std::fs::symlink_metadata(p).unwrap().mode() & 0o7777
    }

    #[test]
    fn the_name_is_spelled_as_the_plugin_spells_it() {
        assert_eq!(name(501), "dev_workriver_desktop_501");
    }

    #[test]
    fn the_directory_is_made_for_this_account_alone_and_taken_again() {
        let tmp = tempfile::tempdir().unwrap();
        for _ in 0..2 {
            assert_eq!(identifier(tmp.path(), "a").as_deref(), Ok("a/client"));
            assert_eq!(mode(&tmp.path().join("a")), 0o700);
        }
    }

    /// Another account's directory cannot be made here without that account: what it could have
    /// left at the path is refused by the same check, its owner being the one part tested apart.
    #[test]
    fn what_another_could_have_put_there_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |n: &str| tmp.path().join(n);
        std::fs::create_dir(at("open")).unwrap();
        std::fs::set_permissions(at("open"), std::fs::Permissions::from_mode(0o777)).unwrap();
        std::fs::write(at("file"), "").unwrap();
        std::fs::create_dir(at("mine")).unwrap();
        std::fs::set_permissions(at("mine"), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink(at("mine"), at("link")).unwrap();
        for n in ["open", "file", "link"] {
            assert!(identifier(tmp.path(), n).is_err_and(|e| e.contains(n)), "{n}");
        }
        assert!(!owned(0, 0o700, true, 501), "the system's or another account's");
        assert!(owned(501, 0o700, true, 501));
    }
}
