//! Where a file the page offers is saved (client.md 2): the account's Downloads folder, under the
//! file's own name. The name comes from the page, so it is content (an agent names what it
//! attaches): its last part alone is used, with no leading dot and nothing that would show it as
//! another name, and never over a file that is there.

use std::path::{Path, PathBuf};

/// The path to save a file the page calls `offered` at in `dir`: numbered when the name is taken,
/// by a file or by a download under way (`taken`).
pub fn save_as(dir: &Path, offered: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name: String = offered.file_name().map(|n| n.to_string_lossy().chars().filter(|c| !c.is_control() && !hides(*c)).collect()).unwrap_or_default();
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

/// Whether `c` turns the direction of what follows, or is not seen: with one, a program's name can
/// end in ".pdf" to the eye. The characters workriver takes out of a message
/// (crates/workriver-chat/src/text.rs); the two joiners stay, which shape letters and emoji.
fn hides(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '\u{180E}' | '\u{E0000}'..='\u{E007F}')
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
            ("invoice\u{202e}fdp.command", "invoicefdp.command"),
            ("\u{200b}.\u{feff}.zshrc", "zshrc"),
            ("\u{2066}\u{e0041}", "download"),
            ("家族👨\u{200d}👩.txt", "家族👨\u{200d}👩.txt"),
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
