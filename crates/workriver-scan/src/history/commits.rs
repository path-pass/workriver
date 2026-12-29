// What changed between two commits, by git's entries alone, and the commits of a range.
use std::path::Path;

use crate::*;

/// The sizes of the objects `specs` names, in one call (`cat-file --batch-check`), in order;
/// None for one git does not have.
pub(crate) fn blob_sizes(dir: &Path, specs: &[String]) -> Result<Vec<Option<u64>>> {
    if specs.is_empty() {
        return Ok(vec![]);
    }
    let input = specs.iter().map(|s| format!("{s}\n")).collect::<String>().into_bytes();
    let out = run_with(dir, &["cat-file", "--batch-check"], &[], Some(input))?;
    let mut found: Vec<Option<u64>> = String::from_utf8_lossy(&out).lines().map(|l| l.rsplit(' ').next().and_then(|n| n.parse().ok()).filter(|_| !l.ends_with(" missing"))).collect();
    found.resize(specs.len(), None);
    Ok(found)
}

/// Where two commits meet: their merge base, None when they never do. Each rev is resolved
/// first (`resolve`): merge-base is given commit ids only.
fn meet(repo: &Path, revs: &[&str]) -> Result<Option<String>> {
    let ids = revs.iter().map(|r| resolve(repo, r)).collect::<Result<Vec<_>>>()?;
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let out = run(repo, &[&["merge-base", "--end-of-options"][..], &ids].concat(), &[1])?;
    Ok(Some(String::from_utf8_lossy(&out).trim().to_string()).filter(|h| !h.is_empty()))
}

/// Where `tip` and its base meet, as `git diff base...tip` takes it: the newest commit of
/// `tip`'s history that the base has, or its upstream when it has one (a branch made from a
/// newer `origin/main` than the local `main`). None when they never do.
pub fn merge_base(repo: &Path, base: &str, tip: &str) -> Result<Option<String>> {
    let upstream = format!("{base}@{{upstream}}");
    let mut revs = vec![tip, base];
    if has_rev(repo, &upstream) {
        revs.push(&upstream);
    }
    // With three, git's merge base of the first and a merge of the other two.
    meet(repo, &revs)
}

/// What changed from commit `from` to commit `to` (two ids), by git's entries alone and in
/// git's order: no text is read. One git call.
pub fn changed(repo: &Path, from: &str, to: &str) -> Result<Vec<Raw>> {
    Ok(raw(&run(repo, &["diff-tree", "-r", "--no-renames", "-z", "--raw", "--no-abbrev", "--end-of-options", from, to], &[])?))
}

/// What commit `hash` (an id) changed, as git reads one commit's change: against its first
/// parent, and a root's against nothing (`--root`, whatever the repository's hash). One git
/// call; entries alone, as [`changed`] gives them.
pub fn changed_in(repo: &Path, hash: &str) -> Result<Vec<Raw>> {
    Ok(raw(&run(repo, &["diff-tree", "-r", "--root", "--no-commit-id", "--diff-merges=first-parent", "--no-renames", "-z", "--raw", "--no-abbrev", "--end-of-options", hash], &[])?))
}

/// The newest commits of `from..to` (two ids, first parent), newest first, at most `most`.
pub fn newest(repo: &Path, from: &str, to: &str, most: usize) -> Result<Vec<Named>> {
    let not = format!("^{from}");
    named(repo, &["-n", &most.to_string(), "--end-of-options", to, &not])
}

/// Whether commit `hash` is one of `from..to` (two ids, first parent), however far back: git
/// lists the range newest first and the list is read as it comes, one id held at a time, and
/// left as soon as `hash` is in it.
pub fn in_range(repo: &Path, from: &str, to: &str, hash: &str) -> Result<bool> {
    let not = format!("^{from}");
    run_until(repo, &["rev-list", "--first-parent", "--end-of-options", to, &not, "--"], |id| id == hash)
}

/// The commits `args` name, first parent, by name only: plumbing's list (`rev-list`), which
/// reads none of `log`'s settings.
fn named(repo: &Path, args: &[&str]) -> Result<Vec<Named>> {
    let fmt = "--format=%H%x00%aI%x00%an%x00%P%x00%(trailers:key=Task,valueonly,unfold,separator=%x2C)%x00%s";
    let out = git(repo, &[&["rev-list", "--no-commit-header", "--first-parent", fmt][..], args, &["--"]].concat())?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(6, '\0').collect();
            let [hash, date, author, parents, task, subject] = f[..] else { return None };
            let task = task.split(',').next().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            Some(Named { hash: hash.into(), subject: subject.into(), author: author.into(), date: date.into(), task, merge: parents.contains(' ') })
        })
        .collect())
}

/// A file a commit changed, by git's count of its lines: none of a binary one, nor of one over
/// the size limit of a text, which no patch shows either.
#[derive(Clone, Debug, PartialEq)]
pub struct Counted {
    pub path: String,
    pub add: u32,
    pub del: u32,
}

/// What each of `commits` (ids git gave) changed, in their order, each read as [`changed_in`]
/// reads one. One git call, no text given back; the attributes that say what is binary are the
/// first one's, the newest of a list.
pub fn what_each_changed(repo: &Path, commits: &[Named]) -> Result<Vec<Vec<Counted>>> {
    let Some(newest) = commits.first() else { return Ok(vec![]) };
    let ids: String = commits.iter().map(|c| format!("{}\n", c.hash)).collect();
    let (attributes, big) = (format!("--attr-source={}", newest.hash), format!("core.bigFileThreshold={MAX_TEXT}"));
    let out = run_with(repo, &[&attributes, "-c", &big, "diff-tree", "--stdin", "-r", "--root", "--always", "--diff-merges=first-parent", "--no-renames", "--no-ext-diff", "--no-textconv", "-z", "--numstat"], &[], Some(ids.into_bytes()))?;
    let mut each: Vec<Vec<Counted>> = vec![];
    for row in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        match &row.splitn(3, |b| *b == b'\t').collect::<Vec<_>>()[..] {
            [_] => each.push(vec![]),
            [add, del, path] if !each.is_empty() => {
                let n = |b: &[u8]| std::str::from_utf8(b).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
                each.last_mut().expect("asked").push(Counted { path: path_of(path).0, add: n(add), del: n(del) });
            }
            _ => return Err(Error::Git("git's count of a commit's lines is not one".into())),
        }
    }
    if each.len() != commits.len() {
        return Err(Error::Git(format!("git told of {} commits where {} were asked", each.len(), commits.len())));
    }
    Ok(each)
}

/// The mode of a side that does not exist, and its object id (git's, in `--raw`).
pub(crate) const GONE: &str = "000000";

/// A submodule pointer's mode (a gitlink: its id is a commit, not a text).
pub(crate) const GITLINK: &str = "160000";

/// One file of `--raw` output: its status ("A", "M", "D", or "T" for a type change: a file made
/// a symlink or a submodule, and the like; anything else shows as modified), path, and each
/// side's mode and object id.
#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub status: String,
    pub path: String,
    pub modes: [String; 2],
    pub ids: [String; 2],
    /// Its path is git's bytes as they are; one that is not UTF-8 is its text with the bytes
    /// it cannot read replaced, never named to git again.
    pub exact: bool,
}

impl Raw {
    /// Whether side `k` (0 before, 1 after) has a text: it exists and is no submodule pointer.
    pub fn texted(&self, k: usize) -> bool {
        self.modes[k] != GONE && self.modes[k] != GITLINK
    }
}

/// `-z --raw` output: `:mode mode id id status` and the path, each ended by a NUL (a line
/// break before the first, in `git log`'s). Only the line break before a `:mode` is
/// formatting: a path is taken as it is, line breaks and all.
pub(crate) fn raw(out: &[u8]) -> Vec<Raw> {
    let mut files = vec![];
    let mut tokens = out.split(|b| *b == 0);
    while let Some(t) = tokens.next() {
        let t = String::from_utf8_lossy(t);
        let Some(meta) = t.trim_start_matches('\n').strip_prefix(':') else { continue };
        let Some(path) = tokens.next() else { break };
        if let [before_mode, after_mode, before_id, after_id, status, ..] = meta.split(' ').collect::<Vec<_>>()[..] {
            let status = if status.starts_with(['A', 'D', 'T']) { status[..1].to_string() } else { "M".into() };
            let (path, exact) = path_of(path);
            files.push(Raw { status, path, modes: [before_mode.into(), after_mode.into()], ids: [before_id.into(), after_id.into()], exact });
        }
    }
    files
}

/// A path as git gave it: its text, and whether that text is its bytes as they are.
fn path_of(bytes: &[u8]) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(p) => (p.to_string(), true),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), false),
    }
}
