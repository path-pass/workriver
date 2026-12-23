//! Stand-in tool turns. Only CLI receipts and the delivery head supply ids.
use std::collections::HashMap;

pub const OPEN: &str = "Add blue as the second line of notes.txt. Commit and have another worker review it. Let me check it, then merge into main, push to origin and reply here with the final commit id.";

// The first two fields name a value to take from this command's output
// and the words before it. Git prints its commit id alone.
type Step = (&'static str, &'static str, &'static str);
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
    pub fn new(harness: &str, root: &str, machine: &str, repo: &str) -> Self {
        let vars = HashMap::from([
            ("h", harness.into()),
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
        if text.starts_with(OPEN) {
            self.vars.insert("p", word(arg("--project ")?)?);
            self.vars.insert("root", word(arg("--thread ")?)?);
            return Some(&[
                ("", "", "workriver brief"),
                ("i", "intent ", "workriver intent add {p} --title Blue --text Add-blue"),
                ("", "", "workriver intent delegate {i} --machine {machine}"),
            ]);
        }
        if text.starts_with("Merge request: branch ") {
            self.vars.insert("q", word(about?)?);
            return Some(&[("", "", "workriver chat post --intent {i} --to teamlead --text 'Merge now'")]);
        }
        Some(match text.lines().next()?.trim() {
            "This intent is delegated to you." => &[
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
            "Assigned to you." if about == self.vars.get("t").map(String::as_str) => &[
                ("", "", "workriver brief"),
                ("", "", "workriver task start {t}"),
                ("", "", "printf 'blue\\n' >> notes.txt"),
                ("", "", "git commit -m blue -- notes.txt"),
                ("sha", "", "git rev-parse HEAD"),
                (
                    "",
                    "",
                    "workriver task evidence {t} --command 'git rev-parse HEAD' --result {sha}",
                ),
                ("", "", "workriver task deliver {t} --text 'Blue added'"),
            ],
            "Blue added" => &[
                (
                    "review",
                    "task ",
                    "workriver task add {i} --line {line} --kind review --reviews {t} --blind --title Check --text Review-blue",
                ),
                (
                    "reader",
                    "assigned to agent ",
                    "workriver task assign {review} --new reader --harness {h} --dir {tree}",
                ),
            ],
            "Assigned to you." if about == self.vars.get("review").map(String::as_str) => &[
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
            "Blue checked" => &[
                ("", "", "workriver agent close {writer} --generation 1"),
                ("", "", "workriver agent close {reader} --generation 1"),
                (
                    "",
                    "",
                    "workriver task add {i} --kind gate --after {review} --title Verify --text Check-blue",
                ),
            ],
            "The user answered the gate: pass." => &[
                ("", "", "workriver line close {line} --text Ready"),
                ("", "", "workriver merge request {line} --branch feat/blue --sha {sha}"),
            ],
            "Merge now" => &[
                ("", "", "git -C {base} fetch origin main"),
                ("", "", "git -C {base} merge --ff-only {sha}"),
                ("", "", "git -C {base} push origin main"),
                ("", "", "workriver merge done {q} --sha {sha} --how fast_forward"),
                ("", "", "workriver team finish {i} --text Merged"),
            ],
            "The team is closed: the intent can be done." => &[
                ("", "", "workriver intent done {i}"),
                (
                    "",
                    "",
                    "workriver chat post --project {p} --thread {root} --to human --text {sha}",
                ),
            ],
            _ => return None,
        })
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
