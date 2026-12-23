//! Where the old runtime's names may appear (docs/design/guards.md, "The ratchet's lists"): a
//! ratchet over the whole repository's sources that has shrunk to nothing. `herdr` (any case)
//! and `pane(s)` are named in no source: the runtime adapter that held them, and every file
//! the ratchet still listed, went with the old system.
//!
//! Not counted: i18n key names (a dictionary's keys, and a quoted string that is one of
//! those keys, such as 'machines.noHerdr': keys stay as they are, their texts count; any
//! other quoted name, such as a runtime method "pane.close", counts), and words used in
//! workriver's own sense (`OWN_SENSE`). `tab` and `workspace` are not checked: workriver
//! has workspaces of its own (an intent runs in one), and `tab` names nothing of the
//! runtime's in the sources.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Files where a word means something of workriver's own, not the runtime's.
const OWN_SENSE: &[(&str, &str, &str)] = &[("frontend/web/src/code/CodeLayer.tsx", "pane", "the file tree beside the diff, a layout term (selector `data-tree=\"pane\"`)")];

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
/// are keys (`'machines.noHerdr'`) in the page's code. Nothing else is taken out.
fn without_keys(rel: &str, text: &str, keys: &BTreeSet<String>) -> String {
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
fn no_runtime_names_in_the_sources() {
    let root = root();
    let mut files = sources(&root.join("crates"), &["rs"]);
    files.extend(sources(&root.join("frontend/web/src"), &["ts", "tsx"]));
    let me = "crates/workriver/tests/boundaries.rs";
    let keys = keys();
    for word in ["herdr", "pane"] {
        let found: BTreeSet<String> = files
            .iter()
            .map(|f| (f.strip_prefix(&root).unwrap().to_string_lossy().into_owned(), f))
            .filter(|(rel, _)| rel != me && !OWN_SENSE.iter().any(|(f, w, _)| f == rel && *w == word))
            .filter(|(rel, f)| names(&without_keys(rel, &std::fs::read_to_string(f).unwrap(), &keys), word))
            .map(|(rel, _)| rel)
            .collect();
        assert!(found.is_empty(), "{word:?} named in {found:?}");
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
    assert!(names("in its pane.", "pane") && names("Panes", "pane") && !names("panel", "pane") && !names("a_pane", "pane"));
}

/// The next code (services.md 11.3): this crate's sources, its tests, and the chat and unit
/// crates.
fn next_code(root: &Path) -> Vec<(String, String)> {
    let mut files = sources(&root.join("crates/workriver/src"), &["rs"]);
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

/// The words of `s`, lower case, split at anything that is not a letter, a digit or `_`.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect()
}

/// What the library's name is checked in (services.md U6): every crate under `crates/` but the
/// sidecar's, whose own file is its own (U6 «a»); not the store, and not this crate's tests,
/// which look behind the store through its door.
fn outside_the_store(root: &Path) -> Vec<(String, String)> {
    const NOT: &[&str] = &["crates/workriver-sidecar/", "crates/workriver/src/store/", "crates/workriver/tests/"];
    let files = sources(&root.join("crates"), &["rs"]).into_iter().map(|f| f.strip_prefix(root).unwrap().to_string_lossy().into_owned());
    files.filter(|rel| !NOT.iter().any(|n| rel.starts_with(n))).map(|rel| { let text = std::fs::read_to_string(root.join(&rel)).unwrap(); (rel, text) }).collect()
}

/// services.md U6: "All SQL is in one store package: the binary's module tree `store/` ...
/// No other module or crate holds a line of it." The types hold it: the store's connection is
/// its own but under the tests' feature (`store/mod.rs`), so no statement runs outside it, and
/// CI checks the library without that feature. What the types do not hold is the library
/// itself, which any module of this crate could name and open the file with: outside the
/// store, no source names `rusqlite`, in code or in prose.
#[test]
fn no_sql_outside_the_store() {
    let found: Vec<_> = outside_the_store(&root()).into_iter().filter(|(_, text)| words(text).iter().any(|w| w == "rusqlite")).map(|(rel, _)| rel).collect();
    assert!(found.is_empty(), "rusqlite named outside the store: {found:?}");
}

/// What a stretch of Rust source is.
#[derive(Clone, Copy, PartialEq)]
enum Lexed {
    Code,
    /// A comment, or a char literal (`'"'`), which is no string.
    Other,
    /// A string literal, plain or raw; its content is between `.1` and `.2`.
    Str(usize, usize),
}

/// The stretches of Rust source `s`, in order, as char ranges: code, comments and char
/// literals, and string literals (plain, with their escapes as written, and raw). A lifetime
/// (`'a`) is code.
fn lex(s: &[char]) -> Vec<(Lexed, usize, usize)> {
    let (mut out, mut i, mut code) = (Vec::new(), 0, 0);
    let mut push = |out: &mut Vec<(Lexed, usize, usize)>, code: &mut usize, kind, start, end| {
        if *code < start {
            out.push((Lexed::Code, *code, start));
        }
        out.push((kind, start, end));
        *code = end;
    };
    while i < s.len() {
        let end = match s[i] {
            '/' if s.get(i + 1) == Some(&'/') => Some((Lexed::Other, s[i..].iter().position(|&c| c == '\n').map_or(s.len(), |n| i + n))),
            '/' if s.get(i + 1) == Some(&'*') => Some((Lexed::Other, (i + 2..s.len().saturating_sub(1)).find(|&j| s[j] == '*' && s[j + 1] == '/').map_or(s.len(), |j| j + 2))),
            '\'' if s.get(i + 1) == Some(&'\\') => Some((Lexed::Other, (i + 2..s.len()).find(|&j| s[j] == '\'').map_or(s.len(), |j| j + 1))),
            '\'' if s.get(i + 2) == Some(&'\'') => Some((Lexed::Other, i + 3)),
            'r' if (i == 0 || !(s[i - 1].is_alphanumeric() || s[i - 1] == '_')) && matches!(s.get(i + 1), Some('"' | '#')) => {
                let hashes = s[i + 1..].iter().take_while(|&&c| c == '#').count();
                (s.get(i + 1 + hashes) == Some(&'"')).then(|| {
                    let start = i + 2 + hashes;
                    let close = (start..s.len()).find(|&j| s[j] == '"' && s[j + 1..].iter().take(hashes).filter(|&&c| c == '#').count() == hashes).unwrap_or(s.len());
                    (Lexed::Str(start, close), (close + 1 + hashes).min(s.len()))
                })
            }
            '"' => {
                let mut j = i + 1;
                while j < s.len() && s[j] != '"' {
                    j += if s[j] == '\\' { 2 } else { 1 };
                }
                Some((Lexed::Str(i + 1, j.min(s.len())), (j + 1).min(s.len())))
            }
            _ => None,
        };
        match end {
            Some((kind, end)) => {
                push(&mut out, &mut code, kind, i, end);
                i = end;
            }
            None => i += 1,
        }
    }
    if code < s.len() {
        out.push((Lexed::Code, code, s.len()));
    }
    out
}

/// `text` without the items compiled for tests only: each `#[cfg(test)]` in code and the item
/// after it, to the end of its braces or its `;`, wherever it is in the file.
fn without_tests(text: &str) -> String {
    let s: Vec<char> = text.chars().collect();
    // The code alone, the rest blanked, so that a brace or the attribute in a string or a
    // comment counts for nothing.
    let mut code: Vec<char> = vec![' '; s.len()];
    for (kind, a, b) in lex(&s) {
        if kind == Lexed::Code {
            code[a..b].copy_from_slice(&s[a..b]);
        }
    }
    let attr: Vec<char> = "#[cfg(test)]".chars().collect();
    let mut cut = vec![false; s.len()];
    let mut i = 0;
    while i + attr.len() <= code.len() {
        if code[i..i + attr.len()] != attr[..] {
            i += 1;
            continue;
        }
        let mut j = i + attr.len();
        while j < code.len() && code[j] != '{' && code[j] != ';' {
            j += 1;
        }
        if j < code.len() && code[j] == '{' {
            let mut depth = 0;
            while j < code.len() {
                match code[j] {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        let end = (j + 1).min(s.len());
        cut[i..end].iter_mut().for_each(|c| *c = true);
        i = end;
    }
    s.iter().zip(cut).filter(|(_, c)| !c).map(|(c, _)| c).collect()
}

/// The string literals of Rust source `text`, in order.
fn literals(text: &str) -> Vec<String> {
    let s: Vec<char> = text.chars().collect();
    lex(&s).into_iter().filter_map(|(kind, _, _)| match kind {
        Lexed::Str(a, b) => Some(s[a..b].iter().collect()),
        _ => None,
    }).collect()
}

/// The `const NAME: &str = "…";` of `text`, by name: what a `{NAME}` in a format string of the
/// same file stands for.
fn str_consts(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("const ") {
        let rest = &text[at + "const ".len()..];
        let Some((name, after)) = rest.split_once(':') else { continue };
        if !name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') {
            continue;
        }
        if let Some(value) = after.trim_start().strip_prefix("&str =").map(str::trim_start).filter(|v| v.starts_with('"') || v.starts_with('r')) {
            if let Some(lit) = literals(value).into_iter().next() {
                out.push((name.to_string(), lit));
            }
        }
    }
    out
}

/// The tables `sql` names: after a word that reads or writes one (`FROM`, `JOIN`, `INTO`,
/// `UPDATE`, `REFERENCES`, `TABLE`), and the table of a `CREATE [UNIQUE] INDEX name ON`; lower
/// case, with an `IF NOT EXISTS` skipped.
fn tables_named(sql: &str) -> Vec<String> {
    let w = words(sql);
    let at = |n: usize| w.get(n).map(String::as_str);
    let past_if_not_exists = |n: usize| if at(n) == Some("if") && at(n + 1) == Some("not") && at(n + 2) == Some("exists") { n + 3 } else { n };
    let mut out = Vec::new();
    for (n, word) in w.iter().enumerate() {
        if ["from", "join", "into", "update", "references", "table"].contains(&word.as_str()) {
            out.extend(w.get(past_if_not_exists(n + 1)).cloned());
        } else if word == "index" && n > 0 && matches!(at(n - 1), Some("create" | "unique")) {
            let name = past_if_not_exists(n + 1);
            if at(name + 1) == Some("on") {
                out.extend(w.get(name + 2).cloned());
            }
        }
    }
    out
}

/// The SQL of a store file: its literals, but those of its items for tests only (which make
/// what they test with any statement), each `{NAME}` of a const of the file written out.
fn sql_of(text: &str) -> Vec<String> {
    let text = without_tests(text);
    let consts = str_consts(&text);
    literals(&text).into_iter().map(|l| consts.iter().fold(l, |l, (name, value)| l.replace(&format!("{{{name}}}"), value))).collect()
}

/// data.md section 3: check for LIMIT 1 in the same literal as ORDER BY
/// starting with a bare id, created_at or updated_at. This misses qualified
/// columns, other first keys, split literals and rows picked in Rust. It cannot
/// tell what a bound limit is (the words of LIMIT ?1 look like LIMIT 1).
#[test]
fn no_clock_or_id_leads_a_store_order_with_limit_one() {
    // Goes with the standing token.
    const STANDING: &str = "SELECT secret FROM token WHERE kind = ?1 AND ended_at IS NULL ORDER BY created_at, secret LIMIT 1";
    let store = root().join("crates/workriver/src/store");
    let mut found = Vec::new();
    for path in sources(&store, &["rs"]) {
        let file = path.strip_prefix(&store).unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        for sql in sql_of(&source) {
            if file == Path::new("access.rs") && sql == STANDING {
                continue;
            }
            let w = words(&sql);
            for (n, pair) in w.windows(2).enumerate() {
                if pair == ["limit", "1"] && let Some(order) = w[..n].windows(2).rposition(|p| p == ["order", "by"])
                    && matches!(w[order + 2].as_str(), "id" | "created_at" | "updated_at")
                {
                    found.push(format!("{}: {sql}", file.display()));
                }
            }
        }
    }
    assert!(found.is_empty(), "ordered picks:\n{}", found.join("\n"));
}

/// The tables `sql` creates.
fn created(sql: &[String]) -> Vec<String> {
    sql.iter()
        .flat_map(|l| {
            let w = words(l);
            (0..w.len()).filter(|&n| w[n] == "create" && w.get(n + 1).map(String::as_str) == Some("table")).flat_map(|n| tables_named(&w[n..].join(" ")).into_iter().take(1)).collect::<Vec<_>>()
        })
        .collect()
}

/// Each file's SQL that names a table another file creates: one line per (file, table).
fn names_of_others(files: &[(String, String)]) -> Vec<String> {
    let sql: Vec<(&String, Vec<String>)> = files.iter().map(|(rel, text)| (rel, sql_of(text))).collect();
    let owners: Vec<(&String, Vec<String>)> = sql.iter().map(|(rel, s)| (*rel, created(s))).collect();
    let mut found = Vec::new();
    for (file, s) in &sql {
        for table in s.iter().flat_map(|l| tables_named(l)) {
            if let Some((other, _)) = owners.iter().find(|(rel, created)| rel != file && created.contains(&table)) {
                found.push(format!("{file} names {table}, {other}'s"));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The modules of `store/` that only the development build compiles (`#[cfg(feature = "dev")]`
/// on their `mod` line in `store/mod.rs`): the generator, which writes every owner's records.
fn dev_only(mod_rs: &str) -> Vec<String> {
    let lines: Vec<&str> = mod_rs.lines().map(str::trim).collect();
    lines.windows(2).filter(|w| w[0] == "#[cfg(feature = \"dev\")]").filter_map(|w| w[1].strip_prefix("pub mod ").or_else(|| w[1].strip_prefix("mod "))?.strip_suffix(';').map(|m| format!("{m}.rs"))).collect()
}

/// code.md 4.1 rules 1 and 3: every table has one owner, and nobody else reads or writes it.
/// In the store, each owner's adapter is its own file: no product file of `store/` (all but
/// those of the development build) names in its SQL a table another file creates. Where a
/// read needs another owner's record it goes through that owner's port, as `views` reads the
/// intents of a project's merge requests through `work`'s.
#[test]
fn no_adapter_names_another_owners_table() {
    let dir = root().join("crates/workriver/src/store");
    let dev = dev_only(&std::fs::read_to_string(dir.join("mod.rs")).unwrap());
    let files: Vec<(String, String)> = sources(&dir, &["rs"])
        .into_iter()
        .filter(|f| !dev.iter().any(|d| f.file_name().unwrap() == d.as_str()))
        .map(|f| (f.strip_prefix(root()).unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&f).unwrap()))
        .collect();
    assert!(dev.contains(&"seed.rs".to_string()), "the generator is the development build's: {dev:?}");
    let found = names_of_others(&files);
    assert!(found.is_empty(), "another owner's table named:\n{}", found.join("\n"));
}

#[test]
fn the_sql_of_a_store_file_is_its_literals_with_its_consts_written_out() {
    let text = r####"
        // a comment: "SELECT 1 FROM intent" is no SQL
        const COLUMNS: &str = "r.id, i.machine_id";
        const FROM: &str = "merge_request r JOIN intent i ON i.id = r.intent_id";
        fn f() { let q = '"'; let b = '{'; let s: &'static str = r#"INSERT INTO task(id) VALUES (1)"#; format!("SELECT {COLUMNS} FROM {FROM}"); }
        #[cfg(test)]
        pub(crate) fn helper() { let _ = "SELECT 1 FROM message"; let _ = "}"; }
        fn g() { let _ = "UPDATE line SET x = 1"; }
        #[cfg(test)]
        const T: &str = "SELECT 1 FROM agent";
        #[cfg(test)]
        mod tests { const T: &str = "SELECT 1 FROM message"; fn t() { if true { let _ = "FROM delivery"; } } }
        fn h() { let _ = "DELETE FROM todo"; }
    "####;
    let sql = sql_of(text);
    let named: Vec<String> = sql.iter().flat_map(|l| tables_named(l)).collect();
    // A helper for tests in the middle of the file hides nothing after it.
    assert_eq!(named, ["intent", "task", "merge_request", "intent", "line", "todo"], "{sql:?}");
    assert_eq!(tables_named("CREATE TABLE IF NOT EXISTS beside(id TEXT)"), ["beside"]);
    assert_eq!(tables_named("CREATE UNIQUE INDEX IF NOT EXISTS action_id ON action(id)"), ["action"]);
}

/// The counter-example the guard must catch: `work` creating an index on chat's `message`, as
/// it once kept `message_gate` for a gate's card, is a table of another named.
#[test]
fn an_index_on_another_owners_table_is_a_name_of_it() {
    let chat = ("store/chat.rs".to_string(), r#"fn v1() { "CREATE TABLE message(id TEXT, record_id TEXT)"; }"#.to_string());
    let work = (
        "store/work.rs".to_string(),
        r#"fn v1() { "CREATE TABLE task(id TEXT);
            CREATE INDEX message_gate ON message(record_id, created_at, id) WHERE record_kind = 'gate';"; }"#
            .to_string(),
    );
    assert_eq!(names_of_others(&[chat.clone(), work]), ["store/work.rs names message, store/chat.rs's"]);
    // A file that creates no table is looked at too.
    let other = ("store/read.rs".to_string(), r#"fn r() { "SELECT id FROM message"; }"#.to_string());
    assert_eq!(names_of_others(&[chat, other]), ["store/read.rs names message, store/chat.rs's"]);
}
