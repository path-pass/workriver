//! The guides agents actually receive, including their shell examples.
use super::*;
use clap::Subcommand;

const GUIDES: [(&str, usize, usize); 9] = [
    ("manager", 260, 0), ("teamlead", 240, 0), ("worker", 240, 0),
    ("chat", 250, 5), ("task", 385, 10), ("manager-work", 400, 7),
    ("plan", 540, 13), ("review", 300, 6), ("merge", 350, 9),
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
fn harness_help_names_the_source() {
    for [command, action] in [["agent","start"],["task","assign"],["intent","lead"]] {
        let help = run(&mut cli(&[command,action,"--help"]),0);
        assert!(help.contains("Harness name from `workriver brief`"),"{help}");
    }
}

#[test]
fn guide_help_and_removed_commands() {
    let help = run(&mut cli(&["guide","--help"]),0);
    let names = run(&mut cli(&["guide"]),0).lines().collect::<Vec<_>>().join(", ");
    assert!(help.contains(&format!("[possible values: {names}]")),"{names}: {help}");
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
    // Clap checks id syntax. Distinct values also let us check which record each
    // argument names, including repeated options such as --after.
    let tasks = &["task","reviews","after","blocks"][..];
    let messages = &["message","thread","before","question"][..];
    let ids = [
        ("T",tasks), ("REVIEW",tasks), ("GATE_OR_TASK",tasks), ("M",messages), ("ROOT",messages), ("O",&["output","input","reviews"]),
        ("I",&["intent"]), ("P",&["project"]), ("L",&["line"]), ("A",&["agent"]),
        ("R",&["repository"]), ("D",&["todo"]), ("F",&["finding","cause"]),
        ("Q",&["request"]), ("MACHINE",&["machine"]),
    ].map(|(name,fields)| (name,fields,workriver_unit::new_id()));
    let mut args = Vec::new();
    for word in line.split_whitespace() {
        let arg = match word.strip_prefix("\"$").and_then(|w| w.strip_suffix('"')) {
            Some("G"|"N") => "1",
            Some("B") => "feat/sample",
            Some("BASE_BRANCH") => "main",
            Some("SHA"|"ACTUAL") => "abcd1234",
            Some("HARNESS_NAME"|"NAME") => "sample",
            Some("FILE"|"CHECK"|"RESULT"|"NOTE"|"SUMMARY"|"BRIEF"|"ANSWER"|"TITLE"|"PURPOSE"|"DIR"|
                "JOB"|"FIX"|"HANDOFF"|"REASON"|"QUESTION"|"CHOICE") => "a value with spaces",
            Some("OTHER_CHOICE") => "another value",
            Some(key) => ids.iter().find(|(name,_,_)| *name == key)
                .ok_or_else(|| format!("unknown placeholder: {word}"))?.2.as_str(),
            None if !word.contains(['$', '"', '\'', '<', '>']) => word,
            _ => return Err(format!("unknown placeholder or quoting: {word}")),
        };
        args.push(arg);
    }
    let parsed = tree().try_get_matches_from(args).map_err(|e|e.to_string())?;
    let mut cmd = &parsed;
    while let Some((_,sub)) = cmd.subcommand() { cmd = sub; }
    for key in cmd.ids().map(|k|k.as_str()) {
        if key == "option" {
            let given = cmd.get_raw(key).unwrap().collect::<Vec<_>>();
            if given.iter().enumerate().any(|(n,v)|given[..n].contains(v)) { return Err(format!("the same option twice: {line}")) }
        }
        if !ids.iter().any(|(_,fields,_)|fields.contains(&key)) { continue }
        for value in cmd.get_raw(key).unwrap() {
            if !ids.iter().any(|(_,fields,id)|fields.contains(&key) && value == id.as_str()) {
                return Err(format!("wrong id for {key}: {line}"));
            }
        }
    }
    Ok(())
}

fn has_option(cmd: &clap::Command, name: &str) -> bool {
    cmd.get_arguments().any(|arg|arg.get_long()==Some(name))
        || cmd.get_subcommands().any(|sub|has_option(sub,name))
}

fn check(text: &str, limit: usize, examples: usize) -> Result<usize,String> {
    let words = text.lines().map(|l| l.strip_prefix("- ").unwrap_or(l).split_whitespace().count()).sum::<usize>();
    if words > limit { return Err(format!("{words} words exceed {limit}")) }
    if let Some(word) = forbidden(text) { return Err(format!("forbidden: {word}")) }
    let mut count = 0;
    let mut lines = text.lines();
    let mut fenced = false;
    while let Some(line) = lines.next() {
        if line == "```sh" && !fenced { fenced = true; continue }
        if line == "```" && fenced { fenced = false; continue }
        if fenced || line.starts_with("    workriver ") {
            let line = if fenced { line } else { &line[4..] };
            if let Some(cmd) = line.strip_suffix(" <<'END'") {
                let end = if fenced { "END" } else { "    END" };
                if !cmd.ends_with(" -") || !lines.any(|l|l==end) { return Err(line.into()) }
                parse(cmd)?;
            } else { parse(line)?; }
            count += 1;
        } else {
            if line.starts_with("workriver ") && !line.starts_with("workriver started you.") {
                parse(line)?;
            }
            for (i,code) in line.split('`').enumerate() {
                if i % 2 == 0 {
                    for name in code.split_whitespace().filter_map(|w|w.strip_prefix("--")) {
                        let name = name.trim_end_matches(['.',',',';',':']);
                        if !has_option(&tree(),name) { return Err(format!("unknown option: --{name}")) }
                    }
                    continue
                }
                match code {
                    "workriver kept N" => parse("workriver kept 1")?,
                    "workriver chat post" => parse("workriver chat post --intent \"$I\" --to human --file -")?,
                    "output list" => parse("workriver output list \"$I\"")?,
                    "output show" => parse("workriver output show \"$O\"")?,
                    "task show" => parse("workriver task show \"$T\"")?,
                    "review"|"merge" => parse(&format!("workriver guide {code}"))?,
                    "--to"|"reply:" => (),
                    _ => parse(code)?,
                }
            }
        }
    }
    if fenced { return Err("unclosed example".into()) }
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
    assert!(total <= 2740,"{total}");
}

#[test]
fn manager_leaves_the_users_check_to_the_gate() {
    let guide = run(&mut cli(&["guide","manager-work"]),0);
    assert!(guide.contains("Your brief says whether new merges need the user's yes. A gate carries the check: do not hold the team for the user's answer. \
        The user answers a gate on the page, and workriver tells the teamlead. Do not have the teamlead report to you in its place."),"{guide}");
}

/// Every role is told where a reply goes and which language it writes in; the recipes say how, and none of
/// their examples answers in the channel.
#[test]
fn replies_stay_in_their_thread_and_agents_write_english() {
    for role in ["manager","teamlead","worker"] {
        let guide = run(&mut cli(&["guide",role]),0);
        assert!(guide.contains("Reply with `workriver chat post`, in the message's thread; only new topics go to the channel."),"{guide}");
        assert!(guide.contains("Write to the user in the language the user writes in. Gates too. Between agents, in tasks, deliveries and commits, write English."),"{guide}");
    }
    let chat = run(&mut cli(&["guide","chat"]),0);
    assert!(chat.contains("Use the place and recipient on the reply line. A new topic is one matter and has no --thread."),"{chat}");
    let manager = run(&mut cli(&["guide","manager-work"]),0);
    assert!(manager.contains("For a merge request, tell the teamlead in its thread to wait or merge now."),"{manager}");
    for name in ["chat","manager-work"] {
        for post in run(&mut cli(&["guide",name]),0).lines().filter(|l| l.starts_with("workriver chat post ")) {
            assert!(post.contains(" --thread \"$ROOT\" ") || post.contains(" --ask "),"{name}: {post}");
        }
    }
}

/// A notice of workriver's gives a place and no recipient, and a post without one is refused: every role
/// is told to choose it then, and the recipe among whom.
#[test]
fn a_reply_line_without_a_recipient_leaves_it_to_the_agent() {
    for role in ["manager","teamlead","worker"] {
        let guide = run(&mut cli(&["guide",role]),0);
        assert!(guide.contains("and `reply:`, the place and `--to` to answer with. Without `--to`, choose one: --to nobody prompts no one."),"{guide}");
    }
    let chat = run(&mut cli(&["guide","chat"]),0);
    assert!(chat.contains("Without a recipient there, and for a new topic, --to is human (the user), manager, teamlead, agent:ID or nobody."),"{chat}");
}

/// How the user is asked: one matter a question, which waits and is settled by its asker, a go-ahead
/// by a gate alone, no message beside a gate; and that a task's text begins with what matters. That
/// nobody asks again in the thread is the refusal's to say, so the manager's recipe says it no more.
#[test]
fn the_user_is_asked_with_a_question_or_a_gate() {
    let guide = |name: &str| run(&mut cli(&["guide",name]),0);
    for (name,says) in [
        ("chat","Ask the user with --ask: one matter, in one line; the text is its background. It waits until answered. Settle it once answered in words or no longer needed. \
            A go-ahead (merge, release, money) is a gate, never --ask."),
        ("chat","\nworkriver chat post --intent \"$I\" --ask \"$QUESTION\" --option \"$CHOICE\" --option \"$OTHER_CHOICE\" --file \"$FILE\"\nworkriver chat settle \"$M\"\n"),
        ("task","Say what to do and when done, and send no message beside it."),
        ("plan","A task's text begins with what matters."),
    ] { assert!(guide(name).contains(says),"{name}: {says}"); }
}

/// A manager looks up what was decided before it proposes or asks. The recipe names the command; what
/// is found, and what is not, is in its help.
#[test]
fn what_was_decided_is_looked_up_by_its_words() {
    let manager = run(&mut cli(&["guide","manager"]),0);
    assert!(manager.contains("Before you propose or ask, find what was decided: `workriver chat find WORDS`, then read it whole."),"{manager}");
    let chat = run(&mut cli(&["guide","chat"]),0);
    assert!(chat.contains("A manager and a teamlead find what was said by its words: `workriver chat find WORDS` (--help has the filters)."),"{chat}");
    let help = run(&mut cli(&["chat","find","--help"]),0).split_whitespace().collect::<Vec<_>>().join(" ");
    for says in ["All phrases must stand in the same message or gate, as written.", "other words of the same meaning are not found, nor traditional characters for simplified ones",
        "1 to 5 phrases of at most 100 characters", "agent:ID: what it posted and asked the user, and with --all its deliveries, findings and handoffs too",
        "Search deliveries, findings, handoffs, notes and notices too", "in UTC"] {
        assert!(help.contains(says),"{says}: {help}");
    }
}

/// What the words saved must not cost: when a recipe is read, what a note is on, and that a commit is not
/// rewritten for its line.
#[test]
fn shorter_sentences_keep_their_conditions() {
    let start = run(&mut cli(&["guide","worker"]),0);
    assert!(start.contains("`workriver guide` lists recipes. Read one before its first use."),"{start}");
    let task = run(&mut cli(&["guide","task"]),0);
    assert!(task.contains("What changes the task, or what you learn later about your finding, is a note on that task or finding, never only a message."),"{task}");
}

/// Nobody presses a finished teamlead to end, and more work in its intent is asked for by name.
#[test]
fn a_finished_team_is_closed_by_workriver_and_its_intent_can_be_opened_again() {
    let manager = run(&mut cli(&["guide","manager-work"]),0);
    for says in ["When a team has finished, workriver closes its teamlead by itself. Do not press the teamlead to end, and do not ask the user to close it.",
        "start it again with --reopen and post the work to its teamlead: it goes on in the same intent and, unless its harness changed, the same conversation.",
        "An abandoned intent cannot be opened again.", "\nworkriver intent start-again \"$I\" --reopen\n"] {
        assert!(manager.contains(says),"{says}: {manager}");
    }
    let merge = run(&mut cli(&["guide","merge"]),0);
    assert!(merge.contains("Finishing the team ends your work: workriver then closes you. Do nothing after it."),"{merge}");
    assert!(merge.contains("add the new tasks, with new workers under new names, and finish again."),"{merge}");
}

/// The lines' folders go when the team finishes: once the workers are closed, for git removes a folder
/// somebody still works in; never by force, and with what the brief says to save looked at first. One
/// that stays holds nothing up, so a line opened again may have its folder still.
#[test]
fn the_lines_worktrees_go_once_the_workers_are_closed_and_one_that_stays_is_named() {
    let merge = run(&mut cli(&["guide","merge"]),0);
    for says in ["close workers and, once told they are closed, remove the lines' worktrees (git worktree remove, never forced; `workriver brief` says what to save first), resolve or withdraw merge requests",
        "and provide a handoff naming any worktree left.",
        "Reuse a reopened line's worktree, or remake it from its branch."] {
        assert!(merge.contains(says),"{says}: {merge}");
    }
}

/// What is waited for or checked after a merge is a task, or the page's chart does not show it. The
/// recipe is read alone at that moment: it gives the commands, in their order, before the team finishes.
/// It comes after what was merged, not after another change's gate, and what is started is the new task.
#[test]
fn a_check_after_the_merge_is_a_task_before_the_team_finishes() {
    let merge = run(&mut cli(&["guide","merge"]),0);
    assert!(merge.contains("Before waiting for or checking anything after a merge (a deployment, the live site), add a task for yourself with --after the merged change's last gate, \
        else its last task. Start, do and deliver it; only then finish. Steps of seconds (a push, opening a PR) get no task."),"{merge}");
    let at = ["workriver merge done ","workriver task add \"$I\" --line \"$L\" --kind tests --after \"$GATE_OR_TASK\" ","workriver task start \"$T\"",
        "workriver task deliver \"$T\" ","workriver team finish "].map(|cmd| merge.lines().position(|l| l.starts_with(cmd)).unwrap_or_else(|| panic!("{cmd}: {merge}")));
    assert!(at.is_sorted(),"{at:?}: {merge}");
}

/// The teamlead starts above every repository, where no harness gives it their rules: it is told to
/// read them before it plans, and that they come before the recipe's own way to merge. A guide names
/// no harness, so not the file either: the brief says which it is, beside the repositories.
#[test]
fn a_teamlead_follows_each_repositorys_own_rules() {
    let lead = run(&mut cli(&["guide","teamlead"]),0);
    assert!(lead.contains("Split it into lines (a branch each) and tasks. First read and follow each repository's agent instructions."),"{lead}");
    let merge = run(&mut cli(&["guide","merge"]),0);
    assert!(merge.contains("On “merge now”, do as the repository's agent instructions say, or else fetch the target branch, merge that commit and push."),"{merge}");
    let manager = run(&mut cli(&["guide","manager"]),0);
    assert!(manager.contains("Teams know project, intent and repository rules only."),"{manager}");
}

/// A manager closes no teamlead: what the user does, and where the manager may do it itself.
#[test]
fn a_running_teamleads_harness_and_model_are_the_users_to_change() {
    let manager = run(&mut cli(&["guide","manager-work"]),0);
    assert!(manager.contains("To change a running teamlead's harness or model, ask the user to close it, set them in the intent's menu and start it again there. \
        Set them yourself with intent lead for a draft, a stopped teamlead or a finished team."),"{manager}");
    let help = run(&mut cli(&["intent","lead","--help"]),0).split_whitespace().collect::<Vec<_>>().join(" ");
    for says in ["Set the teamlead's harness and model: for a draft, a stopped teamlead or a finished team", "Only the user can close a running teamlead",
        "It starts nothing. The next start takes them", "Without it, the model it last used, or the harness's default"] {
        assert!(help.contains(says),"{says}: {help}");
    }
}

/// The examples of a guide, each the lines of one fence.
fn fences(text: &str) -> Vec<Vec<&str>> {
    text.split("```").skip(1).step_by(2).map(|f| f.lines().skip(1).collect()).collect()
}

/// An example that makes an intent makes one, and delegates it: followed line by line, one
/// that starts a to-do and adds an intent makes two for the same work.
fn one_intent_each(text: &str) -> Result<usize,String> {
    let mut ways = 0;
    for example in fences(text) {
        let at = |cmds: &[&str]| example.iter().enumerate()
            .filter(|(_,l)| cmds.iter().any(|c| l.starts_with(c))).map(|(i,_)| i).collect::<Vec<_>>();
        match (&at(&["workriver todo start ","workriver intent add "])[..], &at(&["workriver intent delegate "])[..]) {
            ([],[]) => (),
            ([made],[given]) if made < given => ways += 1,
            _ => return Err(format!("not one intent made and then delegated: {example:?}")),
        }
    }
    Ok(ways)
}

#[test]
fn an_example_makes_one_intent_and_delegates_it() {
    for name in ["manager","manager-work"] {
        let guide = run(&mut cli(&["guide",name]),0);
        let ways = one_intent_each(&guide).unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!(ways, if name == "manager-work" { 2 } else { 0 }, "{name}");
    }
}

/// The goal and the brief are two texts: an example that gave one file for both would hand the team
/// its goal twice. And the brief is not named for the rules, which workriver gives by itself.
#[test]
fn the_goal_and_the_brief_of_an_example_are_two_files() {
    let guide = run(&mut cli(&["guide","manager-work"]),0);
    let file = |example: &[&str],option: &str| example.iter().find_map(|l| l.split_once(option)).map(|(_,rest)| rest.split(' ').next().unwrap().to_owned());
    for example in fences(&guide) {
        let brief = file(&example," --brief-file ");
        assert!(brief.is_none() || (brief.as_deref() == Some("\"$BRIEF\"") && brief != file(&example," --file ")),"{example:?}");
    }
    assert!(guide.contains("The intent's brief holds what only this intent needs."),"{guide}");
}

#[test]
fn starting_a_to_do_is_said_to_make_its_intent() {
    let guide = run(&mut cli(&["guide","manager-work"]),0);
    assert!(guide.contains("Starting a to-do makes its intent, so add no intent for it. Add an intent only for work that is on no to-do."),"{guide}");
    assert!(!guide.contains("Start a to-do or create an intent."));
    for (command, says) in [(["todo","--help"],"Make the to-do's intent; add no intent for it"),
        (["todo","start"],"Make the to-do's intent; add no intent for it"),
        (["intent","--help"],"Add an intent for work that is on no to-do"),
        (["intent","add"],"Add an intent for work that is on no to-do")] {
        let mut args = command.to_vec();
        if args[1] != "--help" { args.push("--help"); }
        let help = run(&mut cli(&args),0);
        assert!(help.contains(says),"{args:?}: {help}");
    }
}

#[test]
fn teamlead_is_guided_to_delegate_implementation() {
    let lead = run(&mut cli(&["guide","teamlead"]),0);
    assert!(lead.contains("Give implement tasks to workers you start."));
    assert!(!lead.contains("Never implement changes yourself."));
    assert!(run(&mut cli(&["guide","plan"]),0).contains("Assign every implement task to a worker you start."));
}

#[test]
fn every_task_is_guided_onto_a_line() {
    let plan = run(&mut cli(&["guide","plan"]),0);
    assert!(plan.contains("Every task is on a line, research, design and a gate too"),"{plan}");
    assert!(plan.contains("If the project has no repository, ask the user to add one: only the user can."),"{plan}");
    for name in ["plan","review","task"] {
        let guide = run(&mut cli(&["guide",name]),0);
        let adds: Vec<_> = guide.lines().filter(|l| l.starts_with("workriver task add ")).collect();
        assert!(!adds.is_empty());
        for add in adds { assert!(add.contains("--line \"$L\"") || add.contains("--blocks "),"{name}: {add}"); }
    }
}

#[test]
fn the_users_gate_follows_the_review() {
    let plan = run(&mut cli(&["guide","plan"]),0);
    let gate = plan.lines().find(|line| line.contains("--gate test")).unwrap();
    assert!(gate.contains(r#"--after "$REVIEW""#),"{gate}");
    let choice = plan.lines().find(|line| line.contains("--option now=")).unwrap();
    assert!(choice.contains(r#"--after "$T""#),"{choice}");
    // What a gate is given to read sets no order: without --after it opens while the review still runs.
    let document = plan.lines().find(|line| line.contains("--gate decide") && line.contains(r#"--input "$O""#)).unwrap();
    assert!(document.contains(r#"--after "$REVIEW""#),"{document}");
}

/// The user's yes is for one commit, so it is asked for last: with the target taken in and the checks
/// passed, and before the request. The manager is told where it reads whether it is needed, and that
/// another check before a merge is for the brief to say.
#[test]
fn the_users_yes_comes_after_the_checks_and_before_the_request() {
    let merge = run(&mut cli(&["guide","merge"]),0);
    assert!(merge.starts_with("Take in the target and pass the checks, in a PR where required. If the project needs the user's yes, or the user asked to be asked, \
        await a merge gate's yes for each exact commit. Close the line with a handoff and request the merge. On “merge now”, "),"{merge}");
    let ask = "workriver task add \"$I\" --line \"$L\" --kind gate --gate merge --commit \"$SHA\" --title \"$TITLE\" --after \"$REVIEW\" --file \"$CHECK\"";
    let at = [ask,"workriver line close ","workriver merge request ","workriver merge done "]
        .map(|cmd| merge.lines().position(|l| l.starts_with(cmd)).unwrap_or_else(|| panic!("{cmd}: {merge}")));
    assert!(at.is_sorted(),"{at:?}: {merge}");
    let plan = run(&mut cli(&["guide","plan"]),0);
    assert!(plan.contains("decide confirms a design or another choice, merge allows one."),"{plan}");
    let manager = run(&mut cli(&["guide","manager"]),0);
    assert!(manager.contains("Put any check the user asks for before merge in the brief."),"{manager}");
}

#[test]
fn guide_responsibilities() {
    let plan = run(&mut cli(&["guide","plan"]),0);
    let worker = run(&mut cli(&["guide","worker"]),0);
    let merge = run(&mut cli(&["guide","merge"]),0);
    assert!(plan.contains("git worktree add from its base; line add only records them"));
    for guide in [&plan, &run(&mut cli(&["guide","task"]),0)] {
        assert!(guide.lines().any(|line| line.contains("--blocks") && line.contains("--option")),"{guide}");
    }
    assert!(plan.contains("When adding a task, a gate too, use --after to name each task whose result it builds on"));
    assert!(plan.contains("even if already delivered, because you cannot set the order later"));
    assert!(plan.contains("drop it with a reason and add it again with --after"));
    assert!(plan.contains("--input for the document it follows"));
    assert!(plan.contains("When a task under way needs the user, or a question bears on it, you or its worker put the gate before it with --blocks, not --after"),
        "the two are refused together");
    assert!(plan.contains("the same worker may take it and the commits stay on the branch"));
    assert!(plan.lines().any(|l| l.starts_with("workriver line add ") && l.contains(r#"--purpose "$PURPOSE""#)), "the page shows what a line is for");
    assert!(plan.contains("run a command only in a gate with the command in a code block with full paths"));
    assert!(worker.contains("Do only what your task asks; your teamlead merges and pushes"));
    assert!(merge.contains("wait for the user to answer the pending approvals"));
}

/// A commit may name its task, which shows it with the task: the guide says what the line is for and asks
/// nobody for it. One without it is linked by its full id, for its code arrives after the turn.
#[test]
fn a_commit_may_name_its_task() {
    let task = run(&mut cli(&["guide","task"]),0);
    assert!(task.contains("A commit's message may end with the Task line `task show` gives: the page then shows it under the task. Or link it later by its full id, never rewrite it."),"{task}");
    assert!(!task.contains("End each commit's message"));
    assert!(task.contains("workriver commit link \"$SHA\" \"$T\"\n"));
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

#[test]
fn guide_id_arguments() {
    let wrong = [
        r#"workriver task assign "$A" "$T""#,
        r#"workriver finding decide "$T" accept"#,
        r#"workriver merge request "$Q" --branch "$B" --sha "$SHA""#,
        r#"workriver intent delegate "$I" --machine "$M""#,
        r#"workriver task add "$I" --kind implement --title "$TITLE" --file "$JOB" --after "$T" --after "$A""#,
        r#"workriver task add "$I" --kind implement --title "$TITLE" --file "$JOB" --input "$T""#,
    ];
    for cmd in wrong {
        assert!(parse(cmd).unwrap_err().starts_with("wrong id for "),"{cmd}");
    }
}

#[test]
fn guide_prose_options() {
    assert!(check("Use --after for order only.",20,0).is_ok());
    assert!(check("Use --afterwards for order only.",20,0).is_err());
    assert!(check("Start a worker, then run workriver task hand --out.",20,0).is_err());
}

#[test]
fn guide_indented_commands() {
    assert!(check("    workriver task deliver --bogus",20,0).unwrap_err().contains("--bogus"));
    assert!(check("    workriver task show \"$T\"",20,1).is_ok());
    assert!(check("    workriver task show \"$T\" --bogus",20,1).is_err());
}
