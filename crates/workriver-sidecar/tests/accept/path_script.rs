//! Stand-in tool turns. Only CLI receipts and the delivery head supply ids.
use std::collections::HashMap;

pub const OPEN: &str = "Add blue as the second line of notes.txt. Commit and have another worker review it. Let me check it, then merge into main, push to origin and reply here with the final commit id.";

// The first two fields name a value to take from this command's output
// and the words before it. Git prints its commit id alone.
type Step = (&'static str, &'static str, &'static str);
const TURNS: &[(&str, &[Step])] = &[
    (
        "open",
        &[
            ("", "", "workriver brief"),
            ("i", "intent ", "workriver intent add {p} --title Blue --text Add-blue"),
            ("", "", "workriver intent delegate {i} --machine {machine}"),
        ],
    ),
    (
        "approve",
        &[("", "", "workriver chat post --intent {i} --to teamlead --text 'Merge now'")],
    ),
    (
        "This intent is delegated to you.",
        &[
            ("", "", "workriver brief"),
            ("", "", "git -C {base} worktree add -b feat/blue {tree} main"),
            (
                "line",
                "line ",
                "workriver line add {i} --title Blue --repository {repo} --branch feat/blue --base main --worktree {tree}",
            ),
            (
                "t",
                "task ",
                "workriver task add {i} --line {line} --kind implement --title Blue --text Add-blue",
            ),
            (
                "writer",
                "agent ",
                "workriver agent start {i} writer --harness {h} --dir {tree}",
            ),
            ("", "", "workriver task assign {t} {writer}"),
        ],
    ),
    (
        "implement",
        &[
            ("", "", "workriver brief"),
            ("", "", "workriver task start {t}"),
            ("", "", "echo blue >> notes.txt"),
            ("", "", "git commit -m blue -- notes.txt"),
            ("sha", "", "git rev-parse HEAD"),
            (
                "",
                "",
                "workriver task evidence {t} --command 'git rev-parse HEAD' --result {sha} --passed",
            ),
            ("", "", "workriver task deliver {t} --text 'Blue added'"),
        ],
    ),
    (
        "Blue added",
        &[
            (
                "review",
                "task ",
                "workriver task add {i} --line {line} --kind review --reviews {t} --blind --title Check --text Review-blue",
            ),
            (
                "reader",
                "assigned to agent ",
                "workriver task assign {review} --new reader --harness {h} --model {model} --dir {tree}",
            ),
        ],
    ),
    (
        "review",
        &[
            ("", "", "workriver brief"),
            ("", "", "workriver task start {review}"),
            ("", "", "git diff main HEAD -- notes.txt"),
            ("checked", "", "git rev-parse HEAD"),
            (
                "",
                "",
                "workriver task deliver {review} --reviewed {checked} --text 'Blue checked'",
            ),
        ],
    ),
    (
        "Blue checked",
        &[
            ("", "", "workriver agent close {writer} --generation 1"),
            ("", "", "workriver agent close {reader} --generation 1"),
            (
                "",
                "",
                "workriver task add {i} --line {line} --kind gate --gate test --after {review} --title Verify --text Check-blue",
            ),
        ],
    ),
    (
        "The user answered the gate: done.",
        &[
            ("", "", "workriver line close {line} --text Ready"),
            ("", "", "workriver merge request {line} --branch feat/blue --sha {sha}"),
        ],
    ),
    (
        "Merge now",
        &[
            ("", "", "git -C {base} fetch origin main"),
            ("", "", "git -C {base} merge --ff-only {sha}"),
            ("", "", "git -C {base} push origin main"),
            ("", "", "workriver merge done {q} --sha {sha} --how fast_forward"),
            ("", "", "workriver team finish {i} --text Merged"),
        ],
    ),
    (
        "The team is closed: the intent can be done.",
        &[
            ("", "", "workriver intent done {i}"),
            (
                "",
                "",
                "workriver chat post --project {p} --thread {root} --to human --text {sha}",
            ),
        ],
    ),
];

// Only receipts unknown before the run become wildcards. The page
// checks the entire expanded command independently before answering.
pub fn ask(root: &std::path::Path, model: &str) -> Vec<String> {
    let mut rules = std::collections::BTreeSet::new();
    for (_, steps) in TURNS {
        for (_, _, command) in *steps {
            let cmd = command
                .split_whitespace()
                .map(|part| match part {
                    "{base}" => root.join("notes").display().to_string(),
                    "{tree}" => root.join("blue").display().to_string(),
                    "{h}" => "claude".into(),
                    "{model}" => model.into(),
                    s if s.starts_with('{') => "*".into(),
                    s => s.to_owned(),
                })
                .collect::<Vec<_>>()
                .join(" ");
            rules.insert(format!("Bash({cmd})"));
        }
    }
    rules.into_iter().collect()
}

#[derive(Default)]
struct Turn {
    steps: &'static [Step],
    capture: Option<(&'static str, &'static str)>,
}

pub struct Script {
    vars: HashMap<&'static str, String>,
    turns: HashMap<String, Turn>,
}

impl Script {
    pub fn new(harness: &str, model: &str, root: &str, machine: &str, repo: &str) -> Self {
        let vars = HashMap::from([
            ("h", harness.into()),
            ("model", model.into()),
            ("machine", machine.into()),
            ("repo", repo.into()),
            ("base", format!("{root}/notes")),
            ("tree", format!("{root}/blue")),
        ]);
        Self {
            vars,
            turns: HashMap::new(),
        }
    }

    fn steps(&mut self, head: &str, text: &str) -> Option<&'static [Step]> {
        let (from, address) = head.split_once(" · reply: ")?;
        let about = from.split_once(" · about ").and_then(|(_, s)| s.split_whitespace().nth(1));
        let arg = |flag: &str| address.split_once(flag)?.1.split_whitespace().next();
        let key = if text.starts_with(OPEN) {
            self.vars.insert("p", word(arg("--project ")?)?);
            self.vars.insert("root", word(arg("--thread ")?)?);
            "open"
        } else if text.starts_with("Merge request: branch ") {
            self.vars.insert("q", word(about?)?);
            "approve"
        } else {
            match text.lines().next()?.trim() {
                "Assigned to you." if about? == self.vars.get("t")? => "implement",
                "Assigned to you." if about? == self.vars.get("review")? => "review",
                "open" | "approve" | "implement" | "review" => return None,
                text => text,
            }
        };
        TURNS.iter().find_map(|(name, steps)| (*name == key).then_some(*steps))
    }

    pub fn next(&mut self, prompt: &str, output: &str) -> Option<String> {
        let (head, text) = prompt.rsplit_once("[workriver] from ")?.1.split_once("\n\n")?;
        if !self.turns.contains_key(head) {
            let steps = self.steps(head, text)?;
            self.turns.insert(head.into(), Turn { steps, capture: None });
        }
        let turn = self.turns.get_mut(head)?;
        if let Some((key, prefix)) = turn.capture.take() {
            let value = if prefix.is_empty() {
                output
                    .split_whitespace()
                    .find(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))?
            } else {
                output.rsplit_once(prefix)?.1.split_whitespace().next()?
            };
            self.vars.insert(key, word(value)?);
        }
        let (&(key, prefix, cmd), rest) = turn.steps.split_first()?;
        turn.steps = rest;
        if !key.is_empty() {
            turn.capture = Some((key, prefix));
        }
        let cmd = self
            .vars
            .iter()
            .fold(cmd.to_owned(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v));
        (!cmd.contains('{')).then_some(cmd)
    }
}

fn word(s: &str) -> Option<String> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| s.to_owned())
}

// Claude sends Bash results in user messages too. A brief can quote
// several deliveries there. Only top-level text carries a new delivery.
pub fn claude_prompt(messages: &[serde_json::Value]) -> &str {
    let delivery = |s: &&str| s.contains("[workriver] from ");
    messages
        .iter()
        .rev()
        .filter(|m| m["role"] == "user")
        .find_map(|m| {
            let content = &m["content"];
            content.as_str().filter(delivery).or_else(|| {
                content.as_array()?.iter().rev()
                    .filter(|b| b["type"] == "text")
                    .find_map(|b| b["text"].as_str().filter(delivery))
            })
        })
        .unwrap_or_default()
}
