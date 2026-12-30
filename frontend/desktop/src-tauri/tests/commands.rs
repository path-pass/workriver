//! What the client can be asked to do (client.md 4): the commands the release registers and the
//! capabilities that name a view for them, read from the files the build takes them from, and
//! from what Tauri's build made of them.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(p: &str) -> String {
    std::fs::read_to_string(root().join(p)).unwrap()
}

/// The names in the first `[…]` after `start` in `text`.
fn names_after(text: &str, start: &str) -> BTreeSet<String> {
    let at = text.find(start).unwrap_or_else(|| panic!("{start} not found"));
    let list = &text[at + start.len()..];
    let list = &list[..list.find(']').unwrap()];
    list.split(',').map(|n| n.trim().trim_matches('"').to_string()).filter(|n| !n.is_empty()).collect()
}

const SEVEN: [&str; 7] = ["url_set", "pty_open", "pty_read", "pty_write", "pty_resize", "pty_close", "pane_set"];

fn seven() -> BTreeSet<String> {
    SEVEN.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_registered_commands_are_these_seven_and_the_capabilities_these_two() {
    // The handlers the client registers, and the commands its build declares.
    assert_eq!(names_after(&read("src/lib.rs"), "tauri::generate_handler!["), seven(), "registered");
    assert_eq!(names_after(&read("build.rs"), ".commands(&["), seven(), "declared");
    // One plugin, which registers no command (single-instance), and no view is given one of it.
    let lib = read("src/lib.rs");
    assert_eq!(lib.matches(".plugin(").count(), 1);
    assert!(lib.contains(".plugin(tauri_plugin_single_instance::init("));
    // The capabilities: two files, each naming one view, no window and no remote address.
    let mut files: Vec<String> = std::fs::read_dir(root().join("capabilities")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files, ["settings.json", "terminal.json"]);
    let cap = |f: &str| -> Value { serde_json::from_str(&read(&format!("capabilities/{f}"))).unwrap() };
    for (f, view, perms) in [("settings.json", "settings", json!(["allow-url-set"])), ("terminal.json", "terminal", json!(["allow-pty-open", "allow-pty-read", "allow-pty-write", "allow-pty-resize", "allow-pty-close", "allow-pane-set"]))] {
        let c = cap(f);
        assert_eq!(c["identifier"], view, "{f}");
        assert_eq!(c["webviews"], json!([view]), "{f}");
        assert_eq!(c["windows"], json!([]), "{f}");
        assert_eq!(c["local"], true, "{f}");
        assert!(c.get("remote").is_none(), "{f} names no remote address");
        assert_eq!(c["permissions"], perms, "{f}");
        let keys: BTreeSet<&str> = c.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["$schema", "description", "identifier", "local", "permissions", "webviews", "windows"].into_iter().collect(), "{f}");
    }
    let conf: Value = serde_json::from_str(&read("tauri.conf.json")).unwrap();
    assert_eq!(conf["app"]["security"]["capabilities"], json!(["settings", "terminal"]));
    assert!(conf.get("plugins").is_none_or(|p| p.as_object().is_none_or(|o| o.is_empty())), "no plugin is configured");
    // What Tauri's build made of them: the client's own permissions are the seven commands'
    // allow and deny, and nothing else.
    let acl: Value = serde_json::from_str(&read("gen/schemas/acl-manifests.json")).unwrap();
    let app: BTreeSet<String> = acl["__app-acl__"]["permissions"].as_object().unwrap().keys().cloned().collect();
    let want: BTreeSet<String> = SEVEN.iter().flat_map(|c| ["allow", "deny"].map(|k| format!("{k}-{}", c.replace('_', "-")))).collect();
    assert_eq!(app, want);
}
