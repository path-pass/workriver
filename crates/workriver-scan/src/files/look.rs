// What a machine's repositories and work trees look like, in one process there: for the
// background read of other machines, which reads a unit again only where it differs.
use std::collections::HashMap;
use std::path::PathBuf;

use crate::*;

/// The script `look` runs, in POSIX sh with git, `xargs -0` and `readlink`. Its arguments
/// are the number of repositories, the repositories, then the work trees: paths are data, never
/// part of its text. It prints `workriver-look 1`, then for each repository its refs, its work
/// trees and its HEAD, for each work tree its HEAD, its `diff HEAD --raw`, its untracked files
/// and what each changed or untracked file holds (`ids`), each as a section: the command's exit
/// code and its output's length in bytes on a line, then the output; then `end`.
/// `ids` gives, in git's order, `F` for a regular file, `L` and the id of where a symlink points,
/// `-` for anything else (a submodule's folder), then the regular files' ids, from git: what
/// tells a file's content, whatever its size or times.
const LOOK: &str = r#"set -u
t=$(mktemp) && n=$(mktemp) || exit 1
trap 'rm -f "$t" "$n"' EXIT
g() { git --no-optional-locks "$@"; }
sec() { "$@" >"$t" 2>/dev/null; c=$?; printf '%d %d\n' "$c" "$(($(wc -c <"$t")))"; cat "$t"; }
at() { case $1 in /*) d=$1 ;; *) d=./$1 ;; esac; }
ids() (
  at "$1"
  { g -C "$d" diff HEAD --no-renames --diff-filter=d -z --name-only && g -C "$d" ls-files --others --exclude-standard -z; } >"$n" || exit 1
  [ -s "$n" ] || exit 0
  cd "$d" && xargs -0 sh -c 'k=$#; while [ "$k" -gt 0 ]; do f=$1; shift; k=$((k - 1)); if [ -L "$f" ]; then printf "L "; readlink -- "$f" | git hash-object --stdin || exit 1; elif [ -f "$f" ]; then printf "F\n"; set -- "$@" "$f"; else printf "%s\n" -; fi; done; [ $# -eq 0 ] || git hash-object --no-filters -- "$@"' sh <"$n"
)
printf 'workriver-look 1\n'
k=$1
shift
while [ "$k" -gt 0 ]; do
  at "$1"
  sec g -C "$d" for-each-ref '--format=%(objectname) %(refname) %(upstream)'
  sec g -C "$d" worktree list --porcelain
  sec g -C "$d" rev-parse HEAD
  shift
  k=$((k - 1))
done
for w in "$@"; do
  at "$w"
  sec g -C "$d" rev-parse HEAD
  sec g -C "$d" diff HEAD --no-renames -z --raw --no-abbrev
  sec g -C "$d" ls-files --others --exclude-standard -z
  sec ids "$w"
done
printf 'end\n'
exit 0
"#;

/// A machine's repositories and work trees as `look` found them, in the order asked.
#[derive(Debug, Default)]
pub struct Look {
    pub repos: Vec<RepoLook>,
    /// None for a work tree git could not read whole, or one with a submodule changed (its
    /// pointer is worked out every time it is read): it is read as before.
    pub trees: Vec<Option<TreeLook>>,
}

/// A repository: its refs (None when they could not be read, as `refs` fails), its work trees
/// by branch (none when they could not be listed) and its HEAD ("" when it has none), as `refs`,
/// `worktrees` and `head` would give them.
#[derive(Debug, Default)]
pub struct RepoLook {
    pub refs: Option<HashMap<String, String>>,
    pub worktrees: HashMap<String, PathBuf>,
    pub head: String,
}

/// A work tree: its HEAD, its changes against it, its untracked files and what each changed
/// or untracked file holds, as given. Two equal looks of one work tree read the same.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TreeLook(Vec<Vec<u8>>);

/// The repositories `repos` and the work trees `trees` of one machine, in one process there
/// (one ssh call to another machine). Output that is not the script's own is an error, as a
/// machine that cannot be reached is: nothing of it is taken.
pub fn look(at: &Runner, repos: &[PathBuf], trees: &[PathBuf]) -> Result<Look> {
    let count = repos.len().to_string();
    let paths: Vec<String> = repos.iter().chain(trees).map(|p| p.to_string_lossy().into_owned()).collect();
    let mut words = vec!["sh", "-c", LOOK, "sh", &count];
    words.extend(paths.iter().map(String::as_str));
    let started = std::time::Instant::now();
    count_call();
    let out = at.command(&words).output()?;
    tracing::debug!(target: "perf", kind = "git", via = if matches!(at, Runner::Local) { "local" } else { "ssh" }, args = "look", ms = started.elapsed().as_millis() as u64, code = out.status.code().unwrap_or(-1), bytes = out.stdout.len());
    if !out.status.success() {
        return Err(Error::Git(format!("look: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    look_in(&out.stdout, repos.len(), trees.len()).ok_or_else(|| Error::Git("look: not the script's output".into()))
}

/// `look`'s output for `repos` repositories and `trees` work trees; None unless it is whole.
fn look_in(out: &[u8], repos: usize, trees: usize) -> Option<Look> {
    let mut rest = out;
    let line = |rest: &mut &[u8]| -> Option<String> {
        let end = rest.iter().position(|b| *b == b'\n')?;
        let l = String::from_utf8(rest[..end].to_vec()).ok()?;
        *rest = &rest[end + 1..];
        Some(l)
    };
    (line(&mut rest)? == "workriver-look 1").then_some(())?;
    // Each section: the exit code, the length, then that many bytes.
    let section = |rest: &mut &[u8]| -> Option<(i32, Vec<u8>)> {
        let head = line(rest)?;
        let (code, len) = head.split_once(' ')?;
        let (code, len): (i32, usize) = (code.parse().ok()?, len.parse().ok()?);
        let body = rest.get(..len)?.to_vec();
        *rest = &rest[len..];
        Some((code, body))
    };
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut look = Look::default();
    for _ in 0..repos {
        let (refs, list, head) = (section(&mut rest)?, section(&mut rest)?, section(&mut rest)?);
        look.repos.push(RepoLook {
            refs: (refs.0 == 0).then(|| crate::history::refs_in(&text(&refs.1))),
            worktrees: if list.0 == 0 { worktrees_in(&text(&list.1)) } else { HashMap::new() },
            head: if head.0 == 0 { text(&head.1).trim().to_string() } else { String::new() },
        });
    }
    for _ in 0..trees {
        let parts = [section(&mut rest)?, section(&mut rest)?, section(&mut rest)?, section(&mut rest)?];
        let whole = parts.iter().all(|(code, _)| *code == 0);
        let pointer = raw(&text(&parts[1].1)).iter().any(|r| r.modes.iter().any(|m| m == GITLINK));
        look.trees.push((whole && !pointer).then(|| TreeLook(parts.into_iter().map(|(_, b)| b).collect())));
    }
    (line(&mut rest)? == "end" && rest.is_empty()).then_some(look)
}
