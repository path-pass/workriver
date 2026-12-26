//! What a `decide` gate offers the user to pick from (task-panel.md 2.5): a question, not a go.
//! The present version's limits and rules, in a record of its own. "Other" ends every list: it is
//! workriver's, is not in the record, and needs a note.

use crate::access::{Error, Why};

const COUNT: std::ops::RangeInclusive<usize> = 2..=8;
const MAX_LABEL: usize = 200;
/// The pick outside the options, with a note that says what to do instead.
pub const OTHER: &str = "other";

/// One option: what is recorded of a pick, and the words the user reads, the asker's.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub struct GateOption {
    pub id: String,
    pub label: String,
    /// Picking it needs a note saying why.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub needs_note: bool,
}

/// Whether nothing of `text` shows once chat has taken out what hides (chat.md 3.2).
fn blank(text: &str) -> bool {
    workriver_chat::clean(text).trim().is_empty()
}

/// What is wrong with a list to pick from, if anything.
pub(super) fn wrong(options: &[GateOption]) -> Option<String> {
    if !COUNT.contains(&options.len()) {
        return Some(format!("a choice has {} to {} options, not {}", COUNT.start(), COUNT.end(), options.len()));
    }
    options.iter().enumerate().find_map(|(k, o)| {
        let id = &o.id;
        if !(1..=32).contains(&id.len()) || !id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')) {
            return Some(format!("an option's ID is 1 to 32 of [a-z0-9-], not {id:?}"));
        }
        if id == OTHER {
            return Some(format!("an option's ID may not be {OTHER}: workriver adds Other with a note to every choice itself"));
        }
        if options[..k].iter().any(|p| &p.id == id) {
            return Some(format!("option {id} is given twice"));
        }
        let lines = o.label.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
        (blank(&o.label) || lines || o.label.chars().count() > MAX_LABEL).then(|| format!("option {id}'s label is one line of 1 to {MAX_LABEL} characters"))
    })
}

/// Whether `picked` with `note` answers the question `options` asks.
pub(super) fn picked(options: &[GateOption], picked: &str, note: Option<&str>) -> Result<(), Error> {
    let refuse = |code, why: String| Err(Error::Invalid(Why::new(code, why).with("option", &picked)));
    let silent = note.is_none_or(blank);
    match options.iter().find(|o| o.id == picked) {
        Some(o) if o.needs_note && silent => refuse("inputs.option_needs_note", format!("option {picked} needs a note saying why")),
        Some(_) => Ok(()),
        None if picked == OTHER && silent => refuse("inputs.option_needs_note", format!("Other ({OTHER}) needs a note: what to do instead of the options")),
        None if picked == OTHER => Ok(()),
        None => {
            let ids: Vec<_> = options.iter().map(|o| o.id.as_str()).collect();
            refuse("inputs.not_an_option", format!("{picked:?} is not one of the options ({}), nor {OTHER} with a note", ids.join(", ")))
        }
    }
}
