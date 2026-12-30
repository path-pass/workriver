//! The bundled documents' text (client.md 2): every string through the dictionaries, and the
//! three languages in step.

use std::collections::BTreeSet;
use std::path::Path;

fn src() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../src"))
}

/// The keys of a dictionary file: each line `  'key': '…',`.
fn keys(lang: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(src().join("i18n").join(format!("{lang}.js"))).unwrap();
    text.lines().filter_map(|l| l.trim().strip_prefix('\'')).filter_map(|l| l.split_once("':")).map(|(k, _)| k.to_string()).collect()
}

#[test]
fn the_three_languages_are_in_step() {
    let en = keys("en");
    assert!(!en.is_empty());
    assert_eq!(keys("zh-CN"), en, "zh-CN");
    assert_eq!(keys("ja"), en, "ja");
}

/// Every key a document names is in the dictionaries.
#[test]
fn every_key_a_document_names_is_there() {
    let en = keys("en");
    for doc in ["service.js", "terminal.js"] {
        let text = std::fs::read_to_string(src().join(doc)).unwrap();
        for part in text.split('\'').skip(1).step_by(2) {
            if part.starts_with("service.") || part.starts_with("terminal.") {
                assert!(en.contains(part), "{doc} names {part}, which no dictionary has");
            }
        }
    }
}
