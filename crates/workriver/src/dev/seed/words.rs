//! Made-up text for the generator: titles, messages, notes. No person's name, no path of
//! anyone's machine: the repository is public.

use fastrand::Rng;

const THINGS: &[&str] = &[
    "parser", "cache", "sync loop", "login page", "export", "search index", "rate limit", "retry policy", "settings view", "audit log", "upload", "migration",
    "billing report", "theme", "keyboard shortcuts", "error page", "webhook", "queue", "scheduler", "sidebar", "release notes", "test fixtures",
];
const VERBS: &[&str] = &["Fix", "Add", "Speed up", "Rework", "Document", "Remove", "Split", "Harden", "Measure", "Simplify"];
const WORDS: &[&str] = &[
    "the", "change", "keeps", "each", "row", "once", "and", "reads", "it", "back", "after", "a", "restart", "so", "nothing", "is", "lost", "when", "two",
    "writers", "meet", "tests", "pass", "on", "both", "machines", "next", "step", "is", "review", "branch", "rebased", "onto", "main", "found", "one",
    "edge", "case", "in", "empty", "input", "handled", "now", "with", "message", "explains", "why", "build", "green",
];

/// Made-up project names.
pub const PROJECTS: &[&str] = &["harbor", "lantern", "orchard", "quarry", "meadow", "beacon", "atlas", "tundra"];
/// Made-up machine names; the first is the machine whose store is the directory given.
pub const MACHINES: &[&str] = &["desk", "lab-1", "lab-2", "studio"];

pub fn pick<'a>(r: &mut Rng, of: &[&'a str]) -> &'a str {
    of[r.usize(..of.len())]
}

pub fn title(r: &mut Rng) -> String {
    format!("{} the {}", pick(r, VERBS), pick(r, THINGS))
}

/// A sentence of `n` words.
pub fn sentence(r: &mut Rng, n: usize) -> String {
    let mut s: Vec<&str> = (0..n.max(1)).map(|_| pick(r, WORDS)).collect();
    let first = s[0].to_string();
    let mut out = String::with_capacity(n * 6);
    out.push_str(&(first[..1].to_uppercase() + &first[1..]));
    for w in s.drain(1..) {
        out.push(' ');
        out.push_str(w);
    }
    out.push('.');
    out
}

/// A message: short, or (one in `long` hundredths) a delivery note of 2 to 20 KB, in lines.
pub fn message(r: &mut Rng, long: usize) -> String {
    if r.usize(..100) < long {
        let want = r.usize(2048..20_480);
        let mut s = String::from("## Delivery note\n\n");
        while s.len() < want {
            s.push_str("- ");
            let n = r.usize(6..16);
            s.push_str(&sentence(r, n));
            s.push('\n');
        }
        s
    } else {
        let n = r.usize(4..24);
        sentence(r, n)
    }
}

/// A commit's hash, made up.
pub fn sha(r: &mut Rng) -> String {
    (0..40).map(|_| char::from_digit(r.u32(..16), 16).unwrap()).collect()
}
