//! Check the inventory against the row numbers and principals in permissions.md.
use std::collections::{BTreeSet, HashMap, HashSet};
use workriver::access::{self, Who};

type Principals = HashSet<Who>;

fn roles(cell: &str, earlier: &HashMap<&str, Principals>) -> Principals {
    use Who::*;
    if let Some(reference) = cell.strip_prefix("whoever may read **its message** (").and_then(|s| s.strip_suffix(')')) {
        return earlier.get(reference).unwrap_or_else(|| panic!("unknown read row {reference}")).clone();
    }

    if cell == "the agent that raised it" {
        return Principals::from([Manager, Teamlead, Worker, BlindWorker]);
    }
    let mut roles = Principals::new();
    for clause in cell.split([';', '.']) {
        // Some Allowed cells give each role its scope after a colon.
        let name = clause.trim().trim_matches('*').split(':').next().unwrap();
        match name {
            "nobody" | "the agent that raised it" => (),
            // Section 1 rules 7 and 8 exclude sidecars, peers and reactions from reads.
            "any authenticated principal" => roles.extend([User, Manager, Teamlead, Worker, BlindWorker]),
            "blind worker" => { roles.insert(BlindWorker); }
            other => { roles.insert(super::who(other)); }
        }
    }
    roles
}

fn table_header(heading: &str) -> &'static str {
    match heading.trim_start_matches('#').split_whitespace().next() {
        Some("3." | "5.") => "| # | Operation | Action · canonical target | Allowed | Scope | State required |",
        Some("4.") => "| # | Operation | Action · canonical target | Allowed | State required |",
        Some("6.") => "| # | Read | Target · what is returned | Allowed | Scope |",
        Some("7.1") => "| # | Notice | Target | Written by |",
        Some("7.2") => "| # | Call | Allowed | State required at the answerer | Effect |",
        Some("7.3") => "| # | Reaction | Target | State required | May write |",
        _ => panic!("unexpected permission table under {heading}"),
    }
}

#[test]
fn row_ids_and_allowed_principals_match_the_permission_tables() {
    let doc = include_str!("../../../../docs/design/next/permissions.md");
    let mut documented = HashMap::new();
    let mut aliases = Vec::new();
    let mut differences = Vec::new();
    let from_writes = &doc[doc.find("\n## 3.").expect("section 3")..];
    let (tables, _) = from_writes.split_once("\n## 8.").expect("section 8");
    let mut inventory_rows_read = 0;
    for section in tables.split("\n#") {
        // Section 7 names the principal once for the whole table.
        let common = ["Every notice is authorized as `", "Authorized as `", "Each runs as `"]
            .into_iter()
            .find_map(|prefix| section.split_once(prefix))
            .map(|(_, rest)| super::who(rest.split(['(', '`']).next().unwrap()));
        let lines: Vec<_> = section.lines().map(str::trim).collect();
        // A Markdown table can omit the outer pipes. Find it by its delimiter row
        // so a table with an unfamiliar header cannot disappear from this check.
        for (index, pair) in lines.windows(2).enumerate() {
            let delimiter = pair[1];
            if !delimiter.contains('|') || !delimiter.trim_matches('|').split('|').all(|cell| {
                let dashes = cell.trim().trim_matches(':');
                !dashes.is_empty() && dashes.bytes().all(|c| c == b'-')
            }) {
                continue;
            }
            assert_eq!(pair[0], table_header(lines[0]), "unexpected permission table header");
            for line in lines[index + 2..].iter().take_while(|line| line.contains('|')) {
                let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
                let id = cells[0];
                if common.is_none() && cells[3] == "as there" {
                    aliases.push((id, cells[2]));
                    continue;
                }
                inventory_rows_read += 1;
                let principals = match common {
                    Some(principal) => Principals::from([principal]),
                    None => roles(cells[3], &documented),
                };
                if let Some(row) = access::rows().iter().find(|r| r.id == id) {
                    let actual: Principals = row.allowed.iter().map(|(who, _)| *who).collect();
                    if actual != principals {
                        differences.push(format!("{id}: document {principals:?}, inventory {actual:?}"));
                    }
                }
                // Check every occurrence, including multiple notices with the same row id.
                documented.insert(id, principals);
            }
        }
    }
    for (alias, references) in aliases {
        for id in references.split(',').map(str::trim) {
            assert!(documented.contains_key(id), "{alias} refers to unknown row {id}");
        }
    }
    let document_ids: BTreeSet<_> = documented.keys().copied().collect();
    let inventory_ids: BTreeSet<_> = access::rows().iter().map(|r| r.id).collect();
    // The two S5 notices share one inventory row. Aliases have no inventory row.
    assert_eq!(inventory_rows_read, access::rows().len() + 1, "number of documented inventory rows");
    assert_eq!(document_ids, inventory_ids);
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
