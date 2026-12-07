//! delivery.md section 4's table, read as text: each row's number, the states it is from,
//! its kinds and the states it goes to. The tests hold the code against this, never the
//! code against itself.
//!
//! The text read is the frozen copy `__fixtures__/delivery.md`: the design the delivery code
//! was built from. docs/design/next/delivery.md is the design from zero (decisions 170 to
//! 186) and has no such table; this copy, this file and the code it is held against go
//! together in step 4 (h).

use workriver::delivery::{Kind, State};

pub struct DocRow {
    pub id: String,
    /// None: not written (or, in To, unchanged). Row 24's From names rows: empty.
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
        let s = [("unclaimed", Unclaimed), ("waiting", Waiting), ("handed", Handed), ("effect", Effect), ("no_effect", NoEffect), ("unknown", Unknown), ("taken_back", TakenBack), ("moot", Moot)]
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

/// Section 2's table B2: each state and the kinds a delivery in it can be of.
pub fn kinds_of_states() -> Vec<(State, Vec<Kind>)> {
    let doc = include_str!("__fixtures__/delivery.md");
    let start = doc.find("| What is known | The page | `delivery.state` | Kinds |").expect("section 2's table B2");
    table_rows(&doc[start..])
        .map(|c| {
            let state = states(c[2])[0].expect("a state");
            let kinds = if c[3] == "all" {
                vec![Kind::Message, Kind::Answer, Kind::Stop, Kind::Close]
            } else {
                c[3].split(", ")
                    .map(|k| match k {
                        "message" => Kind::Message,
                        "answer" => Kind::Answer,
                        "stop" => Kind::Stop,
                        "close" => Kind::Close,
                        other => panic!("kind {other}"),
                    })
                    .collect()
            };
            (state, kinds)
        })
        .collect()
}

/// Read the body of a Markdown table starting at its header.
pub fn table_rows(table: &str) -> impl Iterator<Item = Vec<&str>> {
    assert!(table.starts_with('|'), "expected a table header");
    table.lines().skip(2).take_while(|line| line.starts_with('|')).map(|line| {
        line.trim_matches('|').split('|').map(str::trim).collect()
    })
}

/// The rows of section 4's table, in the document's order.
pub fn rows() -> Vec<DocRow> {
    let doc = include_str!("__fixtures__/delivery.md");
    let start = doc.find("| # | From | Event | Kinds | Written, in this order | To | By |").expect("section 4's table");
    table_rows(&doc[start..])
        .map(|c| DocRow { id: c[0].to_string(), from: states(c[1]), kinds: kinds(c[3]), to: states(c[5]) })
        .collect()
}

/// Whether one row of section 4 has the arrow `from` → `to` for `kind`.
pub fn arrow(row: &DocRow, kind: Kind, from: Option<State>, to: State) -> bool {
    row.kinds.contains(&kind) && row.from.contains(&from) && row.to.contains(&Some(to))
}
