// The command column of agents-cli section 2, including the two forms of assign.
#[test]
fn inventory_complete() {
    use std::collections::{BTreeMap, BTreeSet};
    use clap::{Command, Subcommand};
    use workriver::access::{rows, Section, Who};
    let spec = include_str!("../../../../docs/design/next/agents-cli.md");
    let permissions = include_str!("../../../../docs/design/next/permissions.md");
    let commands = spec.split_once("## 2. The commands").unwrap().1.split_once("## 3.").unwrap().0;
    let (tables, exceptions) = commands.split_once("### 2.5").unwrap();
    fn row_ids(cell: &str) -> impl Iterator<Item = &str> {
        cell.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| w.starts_with(['R', 'W', 'T']) && w.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    }

    let mut planned = BTreeMap::new();
    for line in tables.lines().filter(|l| l.starts_with("| `")) {
        let (names, rest) = line[2..].split_once(" | ").unwrap();
        let grants = rest.rsplit_once(" | ").unwrap().1;
        let ids: Vec<_> = row_ids(grants).collect();
        let names: Vec<_> = names.split('`').skip(1).step_by(2).map(|cmd| {
            if cmd.starts_with("task assign TASK --new") { return "task assign --new".to_owned() }
            cmd.split_whitespace().take_while(|w| w.starts_with(|c: char| c.is_ascii_lowercase())).take(2).collect::<Vec<_>>().join(" ")
        }).collect();
        for (n, name) in names.iter().enumerate() {
            let grants = if names.len() > 1 && ids.len() == names.len() { vec![ids[n]] } else { ids.clone() };
            assert_eq!(grants.is_empty(), name == "guide", "{line}");
            assert!(planned.insert(name.clone(), grants).is_none(), "{name}");
        }
    }

    let expected = [
        ("brief", "R18"), ("guide", ""), ("kept", "R25"),
        ("chat post", "W23 W23a T18 T18a T19 W32 T20"), ("chat settle", "W23b T18b"), ("chat read", "R14"), ("chat show", "R14 R16"), ("chat find", "R29"),
        ("output list", "R26"), ("output show", "R27"),
        ("task show", "R7 R8"), ("task list", "R7 R8"), ("task start", "T8"),
        ("task deliver", "T9 T20"), ("task evidence", "T10 T20"), ("task note", "T10 T20"),
        ("intent show", "R4 R5 R6 R9"), ("agent show", "R12 R19"), ("agent list", "R12 R19"),
        ("intent list", "R4"), ("todo list", "R21"), ("todo show", "R21"),
        ("todo add", "W18"), ("todo edit", "W18"), ("todo rank", "W18"),
        ("todo archive", "W18"), ("todo restore", "W18"), ("todo start", "W18a"),
        ("intent add", "W8"), ("intent edit", "W9"), ("intent lead", "W10"),
        ("intent rank", "W11"), ("intent delegate", "W12"), ("intent start-again", "W13"),
        ("intent abandon", "W14"), ("intent supersede", "W15"), ("intent split", "W16"),
        ("intent done", "W17"), ("rules propose", "W2c"), ("schedule propose", "W43"), ("team finish", "T1"),
        ("line add", "T2"), ("line edit", "T2"), ("line close", "T3"), ("line drop", "T3"),
        ("line reopen", "T4"), ("task add", "T5 T5a"), ("task edit", "T5"), ("task assign", "T6"),
        ("task assign --new", "T6a"), ("task drop", "T7 T7a"), ("finding decide", "T11"), ("finding note", "T10 T20"),
        ("merge request", "T12"), ("merge withdraw", "T13"), ("merge done", "T13a"),
        ("merge failed", "T13a"), ("commit link", "T21"), ("commit unlink", "T21"), ("agent start", "T14"), ("agent stop", "T15"),
        ("agent close", "T16"), ("agent resume", "T17"), ("agent read", "R13"),
    ];
    let tree = workriver::cli::Command::augment_subcommands(Command::new("workriver"));
    fn leaves(tree: &Command, prefix: &str, names: &mut BTreeSet<String>) {
        for sub in tree.get_subcommands() {
            let name = format!("{prefix}{}", sub.get_name());
            if sub.has_subcommands() {
                leaves(sub, &format!("{name} "), names);
            } else {
                names.insert(name);
            }
        }
    }
    let mut shipped = BTreeSet::new();
    leaves(&tree, "", &mut shipped);
    let mut names = BTreeSet::new();
    for (command, grants) in expected {
        let name = command.strip_suffix(" --new").unwrap_or(command);
        names.insert(name.to_owned());
        for id in grants.split_whitespace() {
            let row = permissions.lines().find(|line| line.starts_with(&format!("| {id} |")))
                .unwrap_or_else(|| panic!("missing {id} for {command}"));
            assert!(row.contains(name), "{id} does not name {name}");
        }
        assert_eq!(planned.remove(command).unwrap_or_else(|| panic!("missing {command}")).join(" "), grants, "{command}");
    }
    assert_eq!(shipped, names);
    assert!(planned.is_empty(), "extra commands: {planned:?}");

    let mut covered: BTreeSet<_> = expected.iter().flat_map(|(_, ids)| ids.split_whitespace()).collect();
    let mut exempt = BTreeSet::new();
    for line in exceptions.lines().filter(|line| line.starts_with("| R") && !line.starts_with("| Row")) {
        let (subjects, reason) = line[2..].split_once(" | ").unwrap();
        assert!(!reason.trim_end_matches('|').trim().is_empty(), "{line}");
        exempt.extend(row_ids(subjects));
    }
    assert_eq!(exempt, BTreeSet::from(["R2","R2a","R3","R10","R17","R19","R20"]));
    covered.extend(exempt);
    let documented: BTreeSet<_> = permissions.lines().filter_map(|line| {
        let mut cells = line.strip_prefix("| ")?.split(" | ");
        let id = cells.next()?;
        if !id.starts_with(['R','W','T']) || !id.as_bytes().get(1)?.is_ascii_digit() { return None }
        let allowed = cells.nth(2)?;
        (allowed != "user").then_some(id)
    }).collect();
    assert_eq!(covered, documented);
    // R25 is local to the machine.
    covered.remove("R25");
    let inventory: BTreeSet<_> = rows().iter().filter(|r|
        matches!(r.section, Section::UserAndManagers | Section::TeamMachine | Section::Read)
        && r.allowed.iter().any(|(who, _)| *who != Who::User)).map(|r| r.id).collect();
    assert_eq!(covered, inventory);
}
