//! The client's settings (client.md 2): the page service's URL, the user's, in a file of the
//! client's own under the account's home. Nothing else is kept.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tauri::Url;

use crate::IDENTIFIER;

/// The file under `home`.
pub fn file(home: &Path) -> PathBuf {
    home.join("Library/Application Support").join(IDENTIFIER).join("settings.json")
}

/// The address the user typed, when it is one the client loads: `http` or `https`, with a host.
pub fn address(text: &str) -> Option<Url> {
    Url::parse(text.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// The URL kept in `file`: none when there is no file; an error says what is wrong with the one
/// there is.
pub fn read(file: &Path) -> Result<Option<Url>, String> {
    let text = match std::fs::read(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{} cannot be read: {e}", file.display())),
    };
    let kept: Value = serde_json::from_slice(&text).map_err(|e| format!("{} is not JSON: {e}", file.display()))?;
    match kept["url"].as_str().and_then(address) {
        Some(url) => Ok(Some(url)),
        None => Err(format!("{} holds no http or https address", file.display())),
    }
}

/// Keeps `url` in `file`, whole or not at all.
pub fn write(file: &Path, url: &Url) -> Result<(), String> {
    let new = file.with_extension("new");
    let kept = || {
        std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))?;
        std::fs::write(&new, json!({"url": url.as_str()}).to_string())?;
        std::fs::rename(&new, file)
    };
    kept().map_err(|e: std::io::Error| format!("{}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_http_or_https_address_is_one() {
        for (typed, kept) in [
            ("http://127.0.0.1:48200", "http://127.0.0.1:48200/"),
            ("  https://workriver.example/path?x=1 \n", "https://workriver.example/path?x=1"),
            ("http://[::1]:1/", "http://[::1]:1/"),
        ] {
            assert_eq!(address(typed).map(String::from).as_deref(), Some(kept), "{typed}");
        }
        for typed in ["", "127.0.0.1:48200", "localhost:48200", "file:///etc/hosts", "tauri://localhost/terminal.html", "javascript:alert(1)", "data:text/html,x", "http://", "workriver"] {
            assert_eq!(address(typed), None, "{typed}");
        }
    }

    #[test]
    fn the_url_is_kept_and_read_back() {
        let home = tempfile::tempdir().unwrap();
        let f = file(home.path());
        assert_eq!(read(&f), Ok(None), "none set: not an error");
        for u in ["http://127.0.0.1:1/", "https://workriver.example/"] {
            write(&f, &address(u).unwrap()).unwrap();
            assert_eq!(read(&f), Ok(address(u)));
        }
        let beside: Vec<_> = std::fs::read_dir(f.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(beside, ["settings.json"], "nothing else is left there");
    }

    #[test]
    fn a_file_that_holds_no_address_is_said() {
        let home = tempfile::tempdir().unwrap();
        let f = file(home.path());
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        for bad in ["", "{", "{}", r#"{"url":7}"#, r#"{"url":"file:///etc/hosts"}"#] {
            std::fs::write(&f, bad).unwrap();
            assert!(read(&f).is_err_and(|e| e.contains("settings.json")), "{bad:?}");
        }
    }
}
