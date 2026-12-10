// What a machine's repositories and work trees look like, in one process there: for the
// background read of other machines, which reads a unit again only where it differs.
use std::collections::HashMap;
use std::path::PathBuf;

use super::{FileChange, GONE, LINK, NULL, raw, split0};
use crate::*;

/// The script `look` runs, in POSIX sh with git, `xargs -0`, `readlink` and `stat` (GNU's or
/// BSD's), `MAX_TEXT` in it the text bound. It comes on stdin
/// behind a launcher of one line (`launcher`), which a login shell of any kind passes as it is;
/// the paths follow it on stdin, which it reads as it goes (every command in it reads another
/// input), never in its text: one a line, `R` for a repository or `T` for
/// a work tree, a space, and the path with each byte but `[A-Za-z0-9/._-]` written `\0ooo` for
/// `printf %b`. It prints `workriver-look 1`, then for each repository its refs, its work trees
/// and its HEAD, for each work tree its HEAD, its `diff HEAD --raw`, its untracked files and
/// what each changed or untracked file holds (`ids`), each as a section: the command's exit
/// code and its output's length in bytes on a line, then the output; then `end`.
/// `ids` works from those two listings (git lists a work tree once a look, as a read does; its
/// `diff` may clean a file to compare it, never more often than a read's), and gives, for each
/// untracked file, then each changed one not deleted (its path from `--raw -z`, read in pairs,
/// 100 a batch: a batch cut short inside a pair, where paths are very long, fails the section),
/// a mark, a line break, its
/// path and a NUL: the mark `F` for a regular file, `S` for one over the text bound (its size,
/// from `stat` given `./` and the name, as GNU's takes a bare `-` for its stdin, says so: a read names it only, whatever it holds, so it is not hashed), `L` and
/// the id git gives where a symlink points, `-` for a folder (a submodule's); a file it cannot read (gone since the listing, a
/// readlink that fails) fails the section, as does an environment that moves replace refs
/// out of `refs/replace/` (`GIT_REPLACE_REF_BASE`), where the service does not look for them; then the regular files' ids, from git, given
/// their paths once as a list in batches, in order: the ids of their bytes as they are, which
/// tell a file's content, whatever its size or times. No filter the repository configures runs
/// for them; every git goes through the wrapper `g`, which takes no lock, and writes nothing.
/// It runs every round among the work trees of the user's machines: it removes nothing but its
/// temporary files, each by its name, set once and read-only, so a later reuse of the name is
/// the shell's error and never a removal; never a folder.
pub(crate) const LOOK: &str = r#"set -u
t=$(mktemp) || exit 1
readonly t
trap 'rm -f -- "$t"' EXIT
n=$(mktemp) || exit 1
readonly n
trap 'rm -f -- "$t" "$n"' EXIT
r=$(mktemp) || exit 1
readonly r
trap 'rm -f -- "$t" "$n" "$r"' EXIT
u=$(mktemp) || exit 1
readonly u
trap 'rm -f -- "$t" "$n" "$r" "$u"' EXIT
g() { git --no-optional-locks "$@"; }
put() { o=$1; shift; "$@" >"$o" 2>/dev/null </dev/null; c=$?; printf '%d %d\n' "$c" "$(($(wc -c <"$o")))"; cat "$o"; }
sec() { put "$t" "$@"; }
at() { case $1 in /*) d=$1 ;; *) d=./$1 ;; esac; }
ids() (
  [ "$2" -eq 0 ] && [ -z "${GIT_REPLACE_REF_BASE-}" ] || exit 1
  at "$1"
  xargs -0 -n 200 sh -c '[ $(($# % 2)) -eq 0 ] || exit 1; while [ $# -gt 1 ]; do case $1 in *D) ;; *) printf "%s\000" "$2" ;; esac; shift 2; done' sh <"$u" >>"$n" || exit 1
  [ -s "$n" ] || exit 0
  cd "$d" && : >"$r" || exit 1
  if stat -c %s -- . >/dev/null 2>&1; then z='stat -c %s --'; else z='stat -f %z --'; fi
  xargs -0 sh -c 'for f do printf "%s\000" "./$f"; done' sh <"$n" | xargs -0 $z | xargs -0 sh -c 'g() { git --no-optional-locks "$@"; }; r=$1; shift; for f do read -r s <&3 || exit 1; if [ -L "$f" ]; then l=$(readlink -- "$f" && echo x) || exit 1; printf "L "; printf "%s" "${l%?x}" | g hash-object --no-filters --stdin || exit 1; elif [ -f "$f" ] && [ "$s" -gt MAX_TEXT ]; then printf "S\n"; elif [ -f "$f" ]; then printf "F\n"; printf "%s\000" "$f" >>"$r"; elif [ -d "$f" ]; then printf "%s\n" -; else exit 1; fi; printf "%s\000" "$f"; done' sh "$r" 3<&0 <"$n" || exit 1
  [ ! -s "$r" ] || xargs -0 sh -c 'g() { git --no-optional-locks "$@"; }; g hash-object --no-filters -- "$@"' sh <"$r"
)
printf 'workriver-look 1\n'
while IFS= read -r l; do
  w=$(printf '%b' "${l#? }"; echo x)
  w=${w%x}
  at "$w"
  case $l in
  R*)
    sec g -C "$d" for-each-ref '--format=%(objectname) %(refname) %(upstream)'
    sec g -C "$d" worktree list --porcelain
    sec g -C "$d" rev-parse HEAD
    ;;
  T*)
    sec g -C "$d" rev-parse HEAD
    put "$u" g -C "$d" diff HEAD --no-renames -z --raw --no-abbrev
    e=$c
    put "$n" g -C "$d" ls-files --others --exclude-standard -z
    sec ids "$w" $((e + c))
    ;;
  esac
done
printf 'end\n'
exit 0
"#;

/// The script as it runs, with the text bound.
pub(crate) fn script() -> String {
    LOOK.replace("MAX_TEXT", &super::MAX_TEXT.to_string())
}

/// The one line a machine's login shell is given: `sh` takes exactly the script's bytes from
/// stdin and runs them only when all came (an `x` after them keeps its last line breaks, and
/// the script is ASCII, so the shell's count of characters is that of bytes); what follows on
/// stdin is the script's to read.
pub(crate) fn launcher(script: &str) -> String {
    format!("x=$(dd bs=1 count={} 2>/dev/null; echo x) && [ ${{#x}} -eq {} ] && eval \"${{x%x}}\"", script.len(), script.len() + 1)
}

/// `path` as a line of the script's input after its kind: each byte but `[A-Za-z0-9/._-]`
/// written `\0ooo`, which `printf %b` turns back into it.
fn escaped(kind: u8, path: &std::path::Path) -> Vec<u8> {
    let mut line = vec![kind, b' '];
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
            line.push(b);
        } else {
            line.extend(format!("\\0{b:03o}").bytes());
        }
    }
    line.push(b'\n');
    line
}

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

impl TreeLook {
    /// Whether `files`, a read of this work tree (`live_in`), is what this look saw, worked out
    /// from what was read: the same files with the same git entries, and each file's id as git
    /// would give what was read of it (its text, or a symlink's), the look's; a read with a
    /// binary file never agrees. A read that changed under it (a file A, B, then A again) does
    /// not agree.
    pub fn agrees(&self, files: &[FileChange]) -> bool {
        let [_, diff, untracked, ids] = &self.0[..] else { return false };
        let Some(marks) = marks(ids) else { return false };
        // Each file the look saw: its status, modes and committed id.
        let mut seen: HashMap<String, (String, [String; 2], String)> = raw(&String::from_utf8_lossy(diff)).into_iter().map(|r| (r.path, (r.status, r.modes, r.ids[0].clone()))).collect();
        for path in split0(untracked) {
            let mode = if matches!(marks.get(&path), Some(Mark::Link(_))) { LINK } else { "100644" };
            seen.insert(path, ("A".into(), [GONE.into(), mode.into()], NULL.into()));
        }
        let there = files.iter().filter(|f| f.after_mode != GONE).count();
        files.len() == seen.len()
            && marks.len() == there
            && files.iter().all(|f| {
                let Some((status, modes, before_id)) = seen.get(&f.path) else { return false };
                let entries = *status == f.status && modes[0] == f.before_mode && modes[1] == f.after_mode && *before_id == f.before_id;
                let mark = marks.get(&f.path);
                // Never a binary file: it is shown by the id `git add` gives it, which filters
                // change while its bytes do not, so its work tree is read every round.
                entries
                    && match (mark, &f.after) {
                        (None, _) => f.after_mode == GONE,
                        (Some(Mark::File(id) | Mark::Link(id)), Some(text)) => blob_id(text.as_bytes(), id.len()).as_deref() == Some(id.as_str()),
                        // Named only, as a read gives a file over the text bound.
                        (Some(Mark::Over), None) => f.uncounted && !f.after_binary,
                        _ => false,
                    }
            })
    }
}

/// What the look's `ids` says of one file.
enum Mark {
    File(String),
    /// A regular file over the text bound.
    Over,
    Link(String),
    Other,
}

/// The `ids` section by path; None where it is not in its form.
fn marks(ids: &[u8]) -> Option<HashMap<String, Mark>> {
    let end = ids.iter().rposition(|b| *b == 0).map_or(0, |k| k + 1);
    let mut hashes = std::str::from_utf8(&ids[end..]).ok()?.lines();
    let mut marks = HashMap::new();
    for record in ids[..end].split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let cut = record.iter().position(|b| *b == b'\n')?;
        let mark = match &record[..cut] {
            b"F" => Mark::File(hashes.next()?.to_string()),
            b"-" => Mark::Other,
            b"S" => Mark::Over,
            m => Mark::Link(std::str::from_utf8(m.strip_prefix(b"L ")?).ok()?.to_string()),
        };
        marks.insert(String::from_utf8_lossy(&record[cut + 1..]).into_owned(), mark);
    }
    hashes.next().is_none().then_some(marks)
}

/// The id git gives `bytes` as a file's content (`hash-object`, no filters), in the hash an id
/// of `len` hex digits is in: SHA-1, or SHA-256 in a repository of those.
fn blob_id(bytes: &[u8], len: usize) -> Option<String> {
    use sha1::Digest;
    fn hex(sum: &[u8]) -> String {
        sum.iter().map(|b| format!("{b:02x}")).collect()
    }
    let head = format!("blob {}\0", bytes.len());
    match len {
        40 => Some(hex(&sha1::Sha1::new().chain_update(head).chain_update(bytes).finalize())),
        64 => Some(hex(&sha2::Sha256::new().chain_update(head).chain_update(bytes).finalize())),
        _ => None,
    }
}

/// The repositories `repos` and the work trees `trees` of one machine, in one process there
/// (one ssh call to another machine). Output that is not the script's own is an error, as a
/// machine that cannot be reached is: nothing of it is taken.
pub fn look(at: &Runner, repos: &[PathBuf], trees: &[PathBuf]) -> Result<Look> {
    let script = script();
    let mut input = script.as_bytes().to_vec();
    input.extend(repos.iter().flat_map(|p| escaped(b'R', p)).chain(trees.iter().flat_map(|p| escaped(b'T', p))));
    let launcher = launcher(&script);
    let started = std::time::Instant::now();
    count_call();
    let mut child = at.command(&["sh", "-c", &launcher]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let writer = std::thread::spawn(move || std::io::Write::write_all(&mut stdin, &input));
    let out = child.wait_with_output()?;
    let _ = writer.join();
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
