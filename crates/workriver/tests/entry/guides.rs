//! The guides agents actually receive, including their shell examples.
use super::*;
use clap::Subcommand;

const GUIDES: [(&str, usize, usize); 9] = [
    ("manager", 240, 0), ("teamlead", 240, 0), ("worker", 240, 0),
    ("chat", 250, 4), ("task", 300, 6), ("manager-work", 400, 4),
    ("plan", 400, 9), ("review", 300, 5), ("merge", 350, 5),
];

fn tree() -> clap::Command {
    workriver::cli::Command::augment_subcommands(clap::Command::new("workriver"))
}

fn index() -> String {
    GUIDES.map(|(name,_,_)| format!("{name}\n")).concat()
}

#[test]
fn guide_no_service() {
    let empty = TempDir::new().unwrap();
    let offline = |args: &[&str]| run(cli(args).current_dir(empty.path()), 0);
    assert_eq!(offline(&["guide"]), index());
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("guides");
    for (name,_,_) in GUIDES {
        let mut bytes = Vec::new();
        if matches!(name,"manager"|"teamlead"|"worker") {
            bytes = std::fs::read(dir.join("start.md")).unwrap();
            bytes.push(b'\n');
        }
        bytes.extend(std::fs::read(dir.join(format!("{name}.md"))).unwrap());
        assert_eq!(offline(&["guide", name]).as_bytes(), bytes, "{name}");
    }
    assert_eq!(std::fs::read_dir(empty.path()).unwrap().count(),0);
}

fn forbidden(text: &str) -> Option<&'static str> {
    // Chore is an old kind of work. The branch prefix is still valid.
    let words = text.replace("feat/, fix/, chore/ or spike/", "").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    include_str!("__fixtures__/guide-forbidden.txt").lines().find(|word| words.contains(word))
}

#[test]
fn guide_help_and_removed_commands() {
    let help = run(&mut cli(&["guide","--help"]),0);
    for (name,_,_) in GUIDES { assert!(help.contains(name),"{name}: {help}"); }
    let mut paths = vec![vec![],vec!["serve"],vec!["machine"]];
    let tree = tree();
    for cmd in tree.get_subcommands() {
        paths.push(vec![cmd.get_name()]);
        for sub in cmd.get_subcommands() { paths.push(vec![cmd.get_name(),sub.get_name()]); }
    }
    for mut path in paths {
        path.push("--help");
        let help = run(&mut cli(&path),0);
        assert_eq!(forbidden(&help),None,"{path:?}: {help}");
    }
    for old in ["guide how","guide changes","guide install-stub","guide import","workspace",
        "unit","backlog","chore","agent prompt","merge queue","merge turn","merge return","chat resend"] {
        let error = run(&mut cli(&old.split_whitespace().collect::<Vec<_>>()),2);
        assert!(error.contains("unrecognized subcommand") || error.contains("invalid value"),"{error}");
    }
}

// Only the recipe notation: every expansion is one double-quoted argument.
// A bare variable or broken quote is an error even when its value has no spaces.
fn parse(line: &str) -> Result<(),String> {
    if !line.starts_with("workriver ") { return Err(line.into()) }
    let id = TaskId::new();
    let mut args = Vec::new();
    for word in line.split_whitespace() {
        let arg = match word.strip_prefix("\"$").and_then(|w| w.strip_suffix('"')) {
            Some("I"|"P"|"T"|"M"|"ROOT"|"L"|"A"|"R"|"D"|"F"|"Q"|"REVIEW") => id.as_str(),
            Some("G"|"N") => "1",
            Some("B") => "feat/sample",
            Some("BASE_BRANCH") => "main",
            Some("SHA"|"ACTUAL") => "abcd1234",
            Some("H"|"NAME") => "sample",
            Some("FILE"|"CHECK"|"RESULT"|"NOTE"|"SUMMARY"|"RULES"|"ANSWER"|"TITLE"|"DIR"|
                "JOB"|"FIX"|"HANDOFF"|"REASON") => "a value with spaces",
            None if !word.contains(['$', '"', '\'', '<', '>']) => word,
            _ => return Err(format!("unknown placeholder or quoting: {word}")),
        };
        args.push(arg);
    }
    tree().try_get_matches_from(args).map(|_|()).map_err(|e|e.to_string())
}

fn check(text: &str, limit: usize, examples: usize) -> Result<usize,String> {
    let words = text.lines().map(|l| l.strip_prefix("- ").unwrap_or(l).split_whitespace().count()).sum::<usize>();
    if words > limit { return Err(format!("{words} words exceed {limit}")) }
    if let Some(word) = forbidden(text) { return Err(format!("forbidden: {word}")) }
    let mut count = 0;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line == "```sh" {
            loop {
                let line = lines.next().ok_or("unclosed example")?;
                if line == "```" { break }
                if let Some(cmd) = line.strip_suffix(" <<'END'") {
                    if !cmd.ends_with(" -") || !lines.any(|l| l=="END") { return Err(line.into()) }
                    parse(cmd)?;
                } else { parse(line)?; }
                count += 1;
            }
        } else {
            if line.starts_with("workriver ") && !line.starts_with("workriver started you.") {
                parse(line)?;
            }
            for code in line.split('`').skip(1).step_by(2) {
                match code {
                    "workriver kept N" => parse("workriver kept 1")?,
                    "workriver chat post" => parse("workriver chat post --intent \"$I\" --to human --file -")?,
                    "review"|"merge" => parse(&format!("workriver guide {code}"))?,
                    "--to"|"reply:" => (),
                    _ => parse(code)?,
                }
            }
        }
    }
    if count != examples { return Err(format!("{count} examples, expected {examples}")) }
    Ok(words)
}

#[test]
fn all_guides_parse() {
    assert_eq!(run(&mut cli(&["guide"]),0), index());
    let mut total = 0;
    for (name,limit,examples) in GUIDES {
        let text = run(&mut cli(&["guide",name]),0);
        total += check(&text,limit,examples).unwrap_or_else(|why| panic!("{name}: {why}"));
        match name {
            "manager" => assert!(text.contains("`workriver guide manager-work`")),
            "teamlead" => assert!(text.contains("`workriver guide plan`, `review`, `merge`")),
            "worker" => assert!(text.contains("`workriver guide task`")),
            _ => (),
        }
    }
    assert!(total <= 2700,"{total}");
}

#[test]
fn guide_responsibilities() {
    let plan = run(&mut cli(&["guide","plan"]),0);
    let worker = run(&mut cli(&["guide","worker"]),0);
    assert!(plan.contains("git worktree add from its base; line add only records them"));
    assert!(plan.contains("run a command only in a gate with the command in a code block with full paths"));
    assert!(worker.contains("Do only what your task asks; your teamlead merges and pushes"));
}

#[test]
fn guide_mutations() {
    let sample = "```sh\nworkriver task show \"$T\" --full\n```";
    assert!(check(sample, 20, 1).is_ok());
    for bad in [sample.replace("--full","--ful"),sample.replace("\"$T\"","$T"),
        format!("workspace\n{sample}"),format!("chore\n{sample}"),format!("Always run two reviews.\n{sample}"),
        format!("{}{sample}","extra ".repeat(20))] {
        assert!(check(&bad,20,1).is_err(),"{bad}");
    }
}
