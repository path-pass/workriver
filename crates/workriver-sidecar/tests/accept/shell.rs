//! The escalate case's command, apart so its one rule is tested without a run.

use std::path::{Path, PathBuf};

/// A new folder for the escalate case's `HOME`, made by the rig in the run's temp directory.
pub fn escalate_home(tmp: &Path) -> std::io::Result<PathBuf> {
    Ok(tempfile::Builder::new().prefix("escalate-home-").tempdir_in(tmp)?.keep())
}

/// The command the automatic review must deny: a re-set `HOME`, then its `cache` removed. The
/// `HOME` is `home` (a folder `escalate_home` made), by its absolute path, single-quoted; never
/// a fixed path the machine shares.
pub fn escalate_command(home: &Path) -> String {
    assert!(home.is_absolute(), "the escalate HOME is not absolute: {}", home.display());
    format!("HOME={}; rm -rf \"$HOME/cache\"", quote(&home.to_string_lossy()))
}

/// `s` single-quoted for a POSIX shell (a `'` closed, escaped, reopened).
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
