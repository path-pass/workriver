//! Check the inventory against the row numbers and principals in permissions.md.
use super::node::doc::table_rows;
use std::collections::{BTreeSet, HashMap, HashSet};
use workriver::access::{self, Who};

type Principals = HashSet<Who>;

fn roles(cell: &str, earlier: &HashMap<&str, Principals>) -> Principals {
    use Who::*;
    if let Some(reference) = cell.strip_prefix("whoever may read **its message** (").and_then(|s| s.strip_suffix(')')) {
        return earlier.get(reference).unwrap_or_else(|| panic!("unknown read row {reference}")).clone();
    }

    let mut roles = Principals::new();
    for clause in cell.split([';', '.']) {
        // Some Allowed cells give each role its scope after a colon.
        let name = clause.trim().trim_matches('*').split(':').next().unwrap();
        match name {
            "nobody" => (),
            "the agent that raised it" => roles.extend([Manager, Teamlead, Worker, BlindWorker]),
            // Section 1 rules 7 and 8 exclude sidecars, peers and reactions from reads.
            "any authenticated principal" => roles.extend([User, Manager, Teamlead, Worker, BlindWorker]),
            "blind worker" => { roles.insert(BlindWorker); }
            other => { roles.insert(super::who(other)); }
        }
    }
    roles
}

#[test]
fn row_ids_and_allowed_principals_match_the_permission_tables() {
    let doc = include_str!("../../../../docs/design/next/permissions.md");
    let mut documented = HashMap::new();
    let mut aliases = Vec::new();
    let mut differences = Vec::new();
    let (_, from_writes) = doc.split_once("\n## 3.").expect("section 3");
    let (tables, _) = from_writes.split_once("\n## 8.").expect("section 8");
    for section in tables.split("\n#") {
        // Section 7 names the principal once for the whole table.
        let common = ["Every notice is authorized as `", "Authorized as `", "Each runs as `"]
            .into_iter()
            .find_map(|prefix| section.split_once(prefix))
            .map(|(_, rest)| super::who(rest.split(['(', '`']).next().unwrap()));
        for cells in section.match_indices("\n| # |").flat_map(|(i, _)| table_rows(&section[i + 1..])) {
            let id = cells[0];
            if common.is_none() && cells[3] == "as there" {
                aliases.push((id, cells[2]));
                continue;
            }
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
    for (alias, references) in aliases {
        for id in references.split(',').map(str::trim) {
            assert!(documented.contains_key(id), "{alias} refers to unknown row {id}");
        }
    }
    let document_ids: BTreeSet<_> = documented.keys().copied().collect();
    let inventory_ids: BTreeSet<_> = access::rows().iter().map(|r| r.id).collect();
    assert_eq!(document_ids, inventory_ids);
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
