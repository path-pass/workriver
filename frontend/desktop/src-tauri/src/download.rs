//! Where a file the page offers is saved (client.md 2): the account's Downloads folder, under the
//! file's own name. The name comes from the page, so it is content: its last part alone is used,
//! with no leading dot, and never over a file that is there.

use std::path::{Path, PathBuf};

/// The path to save a file the page calls `offered` at in `dir`: numbered when the name is taken,
/// by a file or by a download under way (`taken`).
pub fn save_as(dir: &Path, offered: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name: String = offered.file_name().map(|n| n.to_string_lossy().chars().filter(|c| !c.is_control()).collect()).unwrap_or_default();
    let name = name.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    let name = Path::new(if name.is_empty() { "download" } else { name });
    let (stem, ext) = (name.file_stem().unwrap_or_default().to_string_lossy(), name.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    let mut to = dir.join(name);
    let mut n = 0;
    while to.symlink_metadata().is_ok() || taken(&to) {
        n += 1;
        to = dir.join(format!("{stem} ({n}){ext}"));
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_part_of_the_offered_name_is_used() {
        let dir = tempfile::tempdir().unwrap();
        for (offered, saved) in [
            ("report.pdf", "report.pdf"),
            ("報告 2.tar.gz", "報告 2.tar.gz"),
            ("../../.zshrc", "zshrc"),
            ("/etc/hosts", "hosts"),
            (".zshrc", "zshrc"),
            ("...x", "x"),
            ("a\n\u{1b}b.txt", "ab.txt"),
            ("..", "download"),
            ("/", "download"),
            ("", "download"),
            (". . ", "download"),
        ] {
            assert_eq!(save_as(dir.path(), Path::new(offered), |_| false), dir.path().join(saved), "{offered:?}");
        }
    }

    #[test]
    fn a_name_that_is_taken_is_numbered() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        std::fs::write(at("a.txt"), "").unwrap();
        assert_eq!(save_as(dir.path(), Path::new("a.txt"), |_| false), at("a (1).txt"));
        // A link to nowhere is there too: written through, it would make a file elsewhere.
        std::os::unix::fs::symlink("/nowhere/x", at("a (1).txt")).unwrap();
        assert_eq!(save_as(dir.path(), Path::new("a.txt"), |_| false), at("a (2).txt"));
        // One being saved now has its name before its file is there.
        assert_eq!(save_as(dir.path(), Path::new("a.txt"), |p| p == at("a (2).txt")), at("a (3).txt"));
        std::fs::write(at("noext"), "").unwrap();
        assert_eq!(save_as(dir.path(), Path::new("noext"), |_| false), at("noext (1)"));
    }
}
