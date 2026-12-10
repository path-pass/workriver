//! Where the runtime's names may appear (docs/design/guards.md, "The ratchet's lists"): a
//! ratchet over the whole repository's sources. `herdr` (any case) and `pane(s)` may appear
//! outside the runtime adapter only in the files listed here; a new file naming them fails, and a listed file that stops naming them must
//! leave its list, so the lists only shrink. A moved file's line follows it in the same commit.
//!
//! Not counted: i18n key names (a dictionary's keys, and a quoted string that is one of
//! those keys, such as 'machines.noHerdr': keys stay as they are, their texts count; any
//! other quoted name, such as a runtime method "pane.close", counts), and words used in
//! workriver's own sense (`OWN_SENSE`). `tab` and `workspace` are not checked: workriver
//! has workspaces of its own (an intent runs in one), and `tab` names nothing of the
//! runtime's in the sources outside the adapter. Of the facade (`FACADE`), the two lines
//! that declare and pick the adapter's module are not counted; every other line of it is.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The runtime adapter's folder, whose files may name them.
const ADAPTER: &str = "crates/workriver/src/runtime/herdr/";

/// The facade, and the only lines of it that may name the adapter: where it declares the
/// adapter's module and picks it. Any other line of the facade counts like any file's.
const FACADE: (&str, &[&str]) = ("crates/workriver/src/runtime/mod.rs", &["mod herdr;", "use herdr as adapter;"]);

/// Files where a word means something of workriver's own, not the runtime's.
const OWN_SENSE: &[(&str, &str, &str)] = &[("frontend/web/src/code/CodeLayer.tsx", "pane", "the file tree beside the diff, a layout term (selector `data-tree=\"pane\"`)")];

const STILL_HERDR: &[&str] = &[
    "crates/workriver/src/server/tests/access.rs",
    "crates/workriver/src/server/tests/conversations.rs",
    "crates/workriver/src/server/tests/machines.rs",
    "crates/workriver/src/server/tests/support.rs",
    "crates/workriver/src/server/tests/work.rs",
    "crates/workriver/tests/caller.rs",
    "crates/workriver/tests/cli.rs",
    "crates/workriver/tests/hosted_service.rs",
    "crates/workriver/tests/output.rs",
];
const STILL_PANE: &[&str] = &[
    "crates/workriver/src/server/tests/access.rs",
    "crates/workriver/src/server/tests/commands.rs",
    "crates/workriver/src/server/tests/conversations.rs",
    "crates/workriver/src/server/tests/machines.rs",
    "crates/workriver/src/server/tests/planning.rs",
    "crates/workriver/src/server/tests/support.rs",
    "crates/workriver/src/server/tests/work.rs",
    "crates/workriver/tests/caller.rs",
    "crates/workriver/tests/cli.rs",
    "crates/workriver/tests/hosted_service.rs",
    "crates/workriver/tests/output.rs",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Every file under `dir` with one of these extensions, skipping build output and packages.
fn sources(dir: &Path, ext: &[&str]) -> Vec<PathBuf> {
    let mut out = vec![];
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy();
        if p.is_dir() {
            if !matches!(name.as_ref(), "target" | "node_modules" | "dist" | ".git") {
                out.extend(sources(&p, ext));
            }
        } else if p.extension().is_some_and(|e| ext.iter().any(|x| e == *x)) {
            out.push(p);
        }
    }
    out
}

/// The key of a dictionary line (`  noHerdr: '…'`, `  'runtime-down': '…'`, `  machines: {`),
/// and what follows its colon.
fn key_of(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let (key, rest) = match line.strip_prefix('\'') {
        Some(quoted) => quoted.split_once("':")?,
        None => line.split_once(':')?,
    };
    (!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then_some((key, rest))
}

/// Every key of the English dictionary (it defines the key set), by its dotted path, and each
/// plural key also without its `_one`/`_other` (as `t()` names it).
fn keys() -> BTreeSet<String> {
    let text = std::fs::read_to_string(root().join("frontend/web/src/i18n/en.ts")).unwrap();
    let body = text.split_once("export const en = {").expect("the dictionary").1;
    let (mut at, mut out) = (Vec::<String>::new(), BTreeSet::new());
    for line in body.lines() {
        if line.trim_start().starts_with('}') {
            at.pop();
        } else if let Some((key, rest)) = key_of(line) {
            if rest.trim() == "{" {
                at.push(key.to_string());
            } else {
                let path = at.iter().map(String::as_str).chain([key]).collect::<Vec<_>>().join(".");
                for plural in ["_one", "_other", "_zero", "_two", "_few", "_many"] {
                    if let Some(base) = path.strip_suffix(plural) {
                        out.insert(base.to_string());
                    }
                }
                out.insert(path);
            }
        }
    }
    out
}

/// The text without i18n key names: a dictionary's keys (in `i18n/`) and quoted strings that
/// are keys (`'machines.noHerdr'`) in the page's code; and the facade without its two
/// declaration lines. Nothing else is taken out.
fn without_keys(rel: &str, text: &str, keys: &BTreeSet<String>) -> String {
    if rel == FACADE.0 {
        return text.lines().filter(|l| !FACADE.1.contains(l)).collect::<Vec<_>>().join("\n");
    }
    if !(rel.ends_with(".ts") || rel.ends_with(".tsx")) {
        return text.to_string();
    }
    let dictionary = rel.contains("/i18n/");
    let mut out = String::new();
    for line in text.lines() {
        let mut line = line.to_string();
        if dictionary && let Some((_, rest)) = key_of(&line) {
            line = rest.to_string();
        }
        let mut kept = String::new();
        let mut rest = line.as_str();
        while let Some(at) = rest.find(['\'', '"']) {
            let q = rest.as_bytes()[at] as char;
            kept += &rest[..=at];
            let after = &rest[at + 1..];
            let Some(end) = after.find(q) else {
                rest = after;
                continue;
            };
            let inner = &after[..end];
            if !keys.contains(inner) {
                kept += inner;
            }
            kept.push(q);
            rest = &after[end + 1..];
        }
        kept += rest;
        out += &kept;
        out.push('\n');
    }
    out
}

fn names(text: &str, word: &str) -> bool {
    let lower = text.to_lowercase();
    if word == "herdr" {
        return lower.contains("herdr");
    }
    lower.match_indices(word).any(|(at, _)| {
        let before = lower[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let rest = &lower[at + word.len()..];
        let rest = rest.strip_prefix('s').unwrap_or(rest);
        before && rest.chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}

#[test]
fn no_runtime_names_outside_the_adapter_but_those_still_listed() {
    let root = root();
    let mut files = sources(&root.join("crates"), &["rs"]);
    files.extend(sources(&root.join("frontend/web/src"), &["ts", "tsx"]));
    let me = "crates/workriver/tests/boundaries.rs";
    let keys = keys();
    for (word, still) in [("herdr", STILL_HERDR), ("pane", STILL_PANE)] {
        let found: BTreeSet<String> = files
            .iter()
            .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().into_owned(), f))
            .filter(|(rel, _)| rel != me && !rel.starts_with(ADAPTER) && !OWN_SENSE.iter().any(|(f, w, _)| f == rel && *w == word))
            .filter(|(rel, f)| names(&without_keys(rel, &std::fs::read_to_string(f).unwrap(), &keys), word))
            .map(|(rel, _)| rel)
            .collect();
        let listed: BTreeSet<String> = still.iter().map(|s| s.to_string()).collect();
        let new: Vec<_> = found.difference(&listed).collect();
        let gone: Vec<_> = listed.difference(&found).collect();
        assert!(new.is_empty(), "{word:?} named outside the runtime adapter, in files not on the list: {new:?}");
        assert!(gone.is_empty(), "{word:?} no longer named in {gone:?}: take them off the list (it only shrinks)");
    }
}

#[test]
fn key_names_and_own_words_do_not_count() {
    let keys = keys();
    assert!(keys.contains("machines.noHerdr") && keys.iter().any(|k| k.ends_with(".reason.runtime-down")) && keys.contains("unit.blocking"), "{keys:?}");
    let page = without_keys("frontend/web/src/machines/Settings.tsx", "t('machines.noHerdr') + 'Herdr is down' + \"pane.close\" + // \"pane.close\"", &keys);
    assert_eq!(page, "t('') + 'Herdr is down' + \"pane.close\" + // \"pane.close\"\n");
    assert!(names(&page, "pane"), "a quoted runtime method that is not a key counts");
    assert_eq!(without_keys("frontend/web/src/i18n/en.ts", "    noHerdr: 'Herdr does not answer',", &keys), " 'Herdr does not answer',\n");
    assert_eq!(without_keys("frontend/web/src/i18n/en.ts", "      'runtime-down': 'Herdr is not reachable',", &keys), " 'Herdr is not reachable',\n");
    // Of the facade, only its two declaration lines are let through, and only written so.
    assert_eq!(without_keys(FACADE.0, "mod herdr;\nuse herdr as adapter;\n/// Herdr\n    mod herdr;", &keys), "/// Herdr\n    mod herdr;");
    assert!(names("in its pane.", "pane") && names("Panes", "pane") && !names("panel", "pane") && !names("a_pane", "pane"));
}

/// The next code (services.md 11.3): this crate's sources but the old system's `server/`,
/// `cli/` and `runtime/`, its tests, and the chat and unit crates.
fn next_code(root: &Path) -> Vec<(String, String)> {
    let mut files = sources(&root.join("crates/workriver/src"), &["rs"]);
    files.retain(|f| !["server", "cli", "runtime"].iter().any(|d| f.starts_with(root.join("crates/workriver/src").join(d))));
    for dir in ["crates/workriver/tests", "crates/workriver-chat", "crates/workriver-unit"] {
        files.extend(sources(&root.join(dir), &["rs"]));
    }
    files.into_iter().map(|f| (f.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap())).collect()
}

/// The real names that hold "hub" and are not it, each listed.
const NOT_HUB: &[&str] = &["github"];

/// Step 4 (c): "page machine" stops being a term (services.md 3), and with it `hub`, its table,
/// and the page's `Hub`. Nothing names a page machine, or holds `hub` in any case (`HubContext`
/// as much as `hub`), in the next code or the page's sources, but the names of [`NOT_HUB`].
#[test]
fn no_page_machine_in_the_next_code() {
    let root = root();
    let me = "crates/workriver/tests/boundaries.rs";
    let mut files = next_code(&root);
    files.extend(sources(&root.join("frontend/web/src"), &["ts", "tsx"]).into_iter().map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap())));
    let mut found = Vec::new();
    for (rel, text) in files {
        if rel == me {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            if names_page_machine(line) {
                found.push(format!("{rel}:{}: {line}", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "the page machine named:\n{}", found.join("\n"));
}

fn names_page_machine(line: &str) -> bool {
    let lower = line.to_lowercase();
    let held = NOT_HUB.iter().fold(lower.clone(), |l, w| l.replace(w, ""));
    ["page machine", "page_machine", "page-machine", "pagemachine"].iter().any(|w| lower.contains(w)) || held.contains("hub")
}

#[test]
fn hub_is_found_in_any_name_that_holds_it() {
    for line in ["const hub = new Hub()", "HubContext", "useHub()", "a HUB_TABLE", "the page machine"] {
        assert!(names_page_machine(line), "{line}");
    }
    for line in ["as GitHub does", "https://github.com/x", "a hum and a bus"] {
        assert!(!names_page_machine(line), "{line}");
    }
}

/// Each `DELETE FROM` in `text`, in any case and spacing: its statement from the verb to the
/// end of its string literal.
fn deletes(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    for (at, _) in lower.match_indices("delete") {
        if lower[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') || !lower[at + "delete".len()..].trim_start().starts_with("from") {
            continue;
        }
        out.push(text[at..at + text[at..].find('"').unwrap_or(text.len() - at)].to_string());
    }
    out
}

/// data.md section 1: "A row ends by a state; none is deleted". The next code's SQL (its
/// sources, not its tests, which make what they test with any statement) deletes no row.
#[test]
fn the_next_code_deletes_no_row() {
    let mut found = Vec::new();
    for (rel, text) in next_code(&root()) {
        if rel.split('/').any(|d| d == "tests") {
            continue;
        }
        found.extend(deletes(&text).into_iter().map(|d| format!("{rel}: {d}")));
    }
    assert!(found.is_empty(), "rows deleted:\n{}", found.join("\n"));
}

#[test]
fn a_delete_is_found_in_any_case_and_spacing_and_prose_is_not_one() {
    for found in ["\"DELETE FROM stand WHERE name = ?1\"", "\"delete\n   from  delivery WHERE thing_id = ?1\"", "format!(\"DELETE FROM {table} WHERE id = ?1\")"] {
        assert_eq!(deletes(found).len(), 1, "{found}");
    }
    assert!(deletes("the rows a deleted from list, undelete from").is_empty());
}

/// Where the next code's SQL is (services.md U6; code.md 4.1 rule 2): its store package.
const STORE: &str = "crates/workriver/src/store/";

/// A source split as the compiler reads it: the contents of its string literals (plain, byte
/// and raw), and its code without them and without comments.
fn literals_and_code(text: &str) -> (Vec<String>, String) {
    let (b, n) = (text.as_bytes(), text.len());
    let (mut strings, mut code, mut i) = (Vec::new(), String::new(), 0);
    while i < n {
        if text[i..].starts_with("//") {
            i += text[i..].find('\n').unwrap_or(n - i);
        } else if text[i..].starts_with("/*") {
            i += text[i..].find("*/").map_or(n - i, |k| k + 2);
        } else if b[i] == b'\'' && i + 2 < n && b[i + 2] == b'\'' {
            // A character literal, `'"'` among them.
            i += 3;
        } else if b[i] == b'r' && text[i + 1..].trim_start_matches('#').starts_with('"') && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let hashes = text[i + 1..].len() - text[i + 1..].trim_start_matches('#').len();
            let start = i + 1 + hashes + 1;
            let end = text[start..].find(&format!("\"{}", "#".repeat(hashes))).map_or(n, |k| start + k);
            strings.push(text[start..end].to_string());
            i = end + 1 + hashes;
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while j < n && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            strings.push(text[i + 1..j.min(n)].to_string());
            i = j + 1;
        } else {
            let c = text[i..].chars().next().unwrap();
            code.push(c);
            i += c.len_utf8();
        }
    }
    (strings, code)
}

/// The words of `s`, lower case, split at anything that is not a letter, a digit or `_`.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect()
}

/// Whether a string literal holds an SQL statement, in any case and spacing: a verb followed,
/// in the same literal, by the word that makes it one (`SELECT … FROM`, `INSERT INTO`,
/// `UPDATE t SET`, `DELETE FROM`, `CREATE TABLE`, `PRAGMA`, …). Prose with a verb alone is
/// not one; a text that reads like a statement ("select one from the list") is taken for one,
/// and is said otherwise.
fn is_statement(literal: &str) -> bool {
    let w = words(literal);
    let next = |k: usize, of: &[&str]| w.get(k + 1).is_some_and(|x| of.contains(&x.as_str()));
    (0..w.len()).any(|k| match w[k].as_str() {
        "select" => w[k + 1..].iter().any(|x| x == "from"),
        "insert" => next(k, &["into", "or"]),
        "update" => w.get(k + 2).is_some_and(|x| x == "set"),
        "delete" => next(k, &["from"]),
        "create" => next(k, &["table", "index", "unique", "trigger", "view", "temp", "temporary"]),
        "alter" => next(k, &["table"]),
        "drop" => next(k, &["table", "index", "trigger", "view"]),
        "pragma" | "explain" => k == 0,
        _ => false,
    })
}

/// services.md U6: "All SQL is in one store package: the binary's module tree `store/` ...
/// No other module or crate holds a line of it." Outside the store, the next code's sources
/// (not its tests, which look behind the store with any statement) hold no SQL statement in a
/// string literal and name `rusqlite` in no code. The old system (`server/`, `cli/`,
/// `runtime/`, workriver-data) and the sidecar's own file (U6 «a») are not the next code's.
#[test]
fn no_sql_outside_the_store() {
    let mut found = Vec::new();
    for (rel, text) in next_code(&root()) {
        if rel.split('/').any(|d| d == "tests") || rel.starts_with(STORE) {
            continue;
        }
        let (strings, code) = literals_and_code(&text);
        found.extend(strings.iter().filter(|s| is_statement(s)).map(|s| format!("{rel}: {s:?}")));
        if words(&code).iter().any(|w| w == "rusqlite") {
            found.push(format!("{rel}: names rusqlite"));
        }
    }
    assert!(found.is_empty(), "SQL outside {STORE}:\n{}", found.join("\n"));
}

#[test]
fn a_statement_is_found_in_any_case_and_spacing_and_prose_is_not_one() {
    let statements = [
        "\"SELECT id FROM agent WHERE role = ?1\"",
        "\"select\n   count(*)  from message\"",
        "format!(\"INSERT INTO {t}(id) VALUES (?1)\")",
        "r#\"UPDATE task SET state = 'done' WHERE id = \"x\"\"#",
        "\"delete from delivery\"",
        "c.execute_batch(\"CREATE TABLE IF NOT EXISTS action(id TEXT)\")",
        "\"PRAGMA journal_mode = WAL\"",
        "\"EXPLAIN QUERY PLAN SELECT 1\"",
        "b\"ALTER TABLE x ADD COLUMN y\"",
    ];
    for text in statements {
        let (strings, _) = literals_and_code(text);
        assert_eq!(strings.iter().filter(|s| is_statement(s)).count(), 1, "{text}");
    }
    let prose = [
        "\"select the one you want\"",
        "\"the update was not set\"",
        "\"insert the text into the card\"",
        "\"create a table of the rows\"",
        "// SELECT id FROM agent\nlet x = 1;",
        "/* INSERT INTO t */ let x = '\"';",
        "\"drop the tables, then explain\"",
    ];
    for text in prose {
        let (strings, _) = literals_and_code(text);
        assert!(!strings.iter().any(|s| is_statement(s)), "{text}");
    }
    let (_, code) = literals_and_code("use rusqlite::Connection; // rusqlite\nlet s = \"rusqlite\";");
    assert_eq!(words(&code).iter().filter(|w| *w == "rusqlite").count(), 1);
}
