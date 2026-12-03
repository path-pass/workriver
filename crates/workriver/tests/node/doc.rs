//! delivery.md section 4's table, read as text: each row's number, the states it is from,
//! its kinds and the states it goes to. The tests hold the code against this, never the
//! code against itself.

use workriver::delivery::{Kind, State};

pub struct DocRow {
    pub id: String,
    /// None: not arrived (or, in To, unchanged). Row 24's From names rows: empty.
    pub from: Vec<Option<State>>,
    pub kinds: Vec<Kind>,
    pub to: Vec<Option<State>>,
}

fn states(cell: &str) -> Vec<Option<State>> {
    use State::*;
    let mut v: Vec<Option<State>> = Vec::new();
    if cell.contains('—') || cell.contains("not arrived") || cell.contains("unchanged") {
        v.push(None);
    }
    if cell.starts_with("rows ") {
        return v;
    }
    for word in cell.split('`').skip(1).step_by(2) {
        let s = [("unclaimed", Unclaimed), ("waiting", Waiting), ("handed", Handed), ("taken", Taken), ("effect", Effect), ("no_effect", NoEffect), ("unknown", Unknown), ("taken_back", TakenBack), ("moot", Moot)]
            .into_iter()
            .find(|(n, _)| *n == word)
            .unwrap_or_else(|| panic!("state {word}"));
        v.push(Some(s.1));
    }
    v
}

fn kinds(cell: &str) -> Vec<Kind> {
    if cell == "all" {
        return vec![Kind::Message, Kind::Answer, Kind::Stop, Kind::Close];
    }
    cell.split(' ')
        .map(|k| match k {
            "M" => Kind::Message,
            "A" => Kind::Answer,
            "St" => Kind::Stop,
            "C" => Kind::Close,
            other => panic!("kind {other}"),
        })
        .collect()
}

/// The rows of section 4's table, in the document's order.
pub fn rows() -> Vec<DocRow> {
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/next/delivery.md")).unwrap();
    let start = doc.find("| # | From | Event | Kinds | Actor | Written, in this order | To | By |").expect("section 4's table");
    doc[start..]
        .lines()
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .map(|l| {
            let c: Vec<&str> = l.split('|').map(str::trim).collect();
            DocRow { id: c[1].to_string(), from: states(c[2]), kinds: kinds(c[4]), to: states(c[7]) }
        })
        .collect()
}
