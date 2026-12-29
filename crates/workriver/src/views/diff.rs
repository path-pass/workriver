//! `lines/{id}/diff` (R17; page.md 5.2 and 21.3's A5a): a line's change against its base, or
//! one commit of it, and the line's commits, read by `workriver-scan` at its repository's
//! place on this machine (`projects::places`, under R17's ReadDiff).
//!
//! **One reading is one snapshot** (rule 4): it is read between two commits, where the line's
//! branch meets its base and the branch's tip, resolved by the first page; a position carries
//! both, so going on reads the same diff however the branch moved since, and a new reading
//! sees the move. With the two commits fixed, the list of changed files is the same on every
//! read: a position names the place in it reached (an ordinal, in git's order), never a path.
//!
//! **One request reads a bounded amount**: the changed files are listed by their entries
//! first, no text read; git's patch is then made for that page's files alone, each blob's
//! size asked before git reads it ([`FILES_PER_PAGE`], [`PAGE_BYTES`] of the texts git
//! compares, and the size limit of one text in `workriver-scan`, over which a file keeps its
//! path and state with no patch), so a page's patch is at most about its texts' bytes and a
//! byte a line; the line's commits are listed up to [`COMMITS_LISTED`], newest first.
//!
//! **A file's change is git's own patch** (its hunks, its binary and mode lines), counted in
//! its hunks: the page draws it as it is, and no line diff is run anywhere else.
//!
//! **The first page names the whole reading, a page after it only its own files**: the
//! first page lists the line's commits and the changed files' paths and states, as many as
//! make [`TREE_ROWS`] rows of the tree and how many more (the list is made for the window
//! anyway: no git call more), so the page's tree is whole from the start up to that bound; a
//! page read on from a position gives its files alone, and lists no commits.

use std::path::{Path, PathBuf};

use workriver_scan::{self as scan, Diffed, FilePatch, Named};
use crate::store::Sqlite;
use workriver_unit::Backend;

use super::View;
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids::{LineId, MachineId, TaskId};
use crate::projects;
use crate::work;

/// How many files a page holds at most (page.md 14.1: a large diff is paged by file).
pub const FILES_PER_PAGE: u32 = 50;
/// How many bytes of the texts git compares a page's files may have at most; a page holds
/// one file at least.
pub const PAGE_BYTES: u64 = 4 << 20;
/// How many of the line's commits an answer lists, the newest; any of the line's commits can
/// be asked for.
pub const COMMITS_LISTED: usize = 200;
/// How many paths of its commits' files an answer of [`commits`] gives in all, the newest
/// commits' first.
pub const COMMIT_PATHS: usize = 2000;
/// How many rows of the tree of changed files the first page's paths make at most: a file and
/// each folder it opens are a row each. The page draws the tree whole (page.md 5.2): 1,000
/// rows took 31 ms to build and lay out in Chromium and 100 ms in WebKit (10 cores, load 158);
/// 2,000, 65 and 210 ms.
pub const TREE_ROWS: usize = 1000;

/// Where a reading of a line's diff is: the two commits it is read between, and how many of
/// its changed files were given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffAt {
    pub from: String,
    pub to: String,
    pub given: u64,
}

/// What the first page of a reading lists beside its files.
pub struct Listed {
    pub commits: Vec<Named>,
    pub more_commits: bool,
    /// `(path, state)` of the changed files, in the reading's order, from the first, as many
    /// as make [`TREE_ROWS`] rows of the tree; and how many after them are not listed.
    pub paths: Vec<(String, String)>,
    pub more_paths: usize,
}

/// A page of a line's diff.
pub struct Diff {
    /// Where the line's branch meets its base (`base...head`), and the branch's tip.
    pub from: String,
    pub to: String,
    /// The one commit read, when one was asked for.
    pub commit: Option<String>,
    /// The first page's: the line's newest commits between `from` and `to`, newest first,
    /// at most [`COMMITS_LISTED`], and whether older ones are not listed; and the reading's
    /// changed files, in its order, by their paths and states, up to [`TREE_ROWS`] rows of the
    /// tree, and how many more. None on a page read on from a position.
    pub listed: Option<Listed>,
    /// The changed files with git's patch of each: from `from` to `to`, or the commit's own.
    pub files: Vec<FilePatch>,
    /// Where the next page goes on from; none at the end.
    pub next: Option<DiffAt>,
}

/// The line's diff as the caller may read it (R17), from `at` on: the whole line's, or the
/// one `commit` of it (an id); up to `limit` files (the entry clamps it to
/// [`FILES_PER_PAGE`]) within [`PAGE_BYTES`].
#[allow(clippy::too_many_arguments)]
pub fn line(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, id: &LineId, commit: Option<&str>, at: Option<&DiffAt>, limit: u32) -> Result<Diff, Error> {
    let code = b.read(|v| code(b, v, c, me, data, id))?;
    let repo = code.repo.as_path();
    let unreadable = |e: scan::Error| unreadable(id, e);
    let (from, to) = match at {
        Some(a) => (a.from.clone(), a.to.clone()),
        None => ends(&code, id)?,
    };
    let entries = changed(repo, id, &from, &to, commit)?;
    let given = at.map_or(0, |p| p.given) as usize;
    // A position past the end of the list it names is not one of its places (rule 4).
    entries.get(given..).ok_or_else(|| Error::Invalid(Why::new("position.invalid", "the row this position was read up to is no longer in this list: read the list again from its start")))?;
    let of = diffed(&from, &to, commit);
    let items = scan::patches(repo, of, &entries, given, limit as usize, PAGE_BYTES).map_err(unreadable)?;
    let reached = given + items.len();
    let total = entries.len();
    let next = (reached < entries.len()).then(|| DiffAt { from: from.clone(), to: to.clone(), given: reached as u64 });
    let listed = match at {
        Some(_) => None,
        None => {
            let (commits, more_commits) = newest(repo, id, &from, &to)?;
            let paths = listed(entries);
            let more_paths = total - paths.len();
            Some(Listed { commits, more_commits, paths, more_paths })
        }
    };
    Ok(Diff { from, to, commit: commit.map(str::to_string), listed, files: items, next })
}

/// Where the line is now: where its branch meets its base, and the branch's tip.
fn ends(code: &Code, id: &LineId) -> Result<(String, String), Error> {
    let unreadable = |e: scan::Error| unreadable(id, e);
    let to = scan::resolve(&code.repo, &code.branch).map_err(unreadable)?;
    let from = scan::merge_base(&code.repo, &code.base, &to).map_err(unreadable)?.ok_or_else(|| Error::Invalid(Why::new("diff.no_base", format!("line {id}'s branch {} never meets its base {}", code.branch, code.base)).with("line", id)))?;
    Ok((from, to))
}

/// The commits of a reading, at most [`COMMITS_LISTED`], and whether older ones are not listed.
fn newest(repo: &Path, id: &LineId, from: &str, to: &str) -> Result<(Vec<Named>, bool), Error> {
    let mut commits = scan::newest(repo, from, to, COMMITS_LISTED + 1).map_err(|e| unreadable(id, e))?;
    let more = commits.len() > COMMITS_LISTED;
    commits.truncate(COMMITS_LISTED);
    Ok((commits, more))
}

/// What one commit changed: its files and lines counted, and the files' paths, as many as the
/// answer has room for; none of a merge's, which are what it brought in.
pub struct Changed {
    pub files: usize,
    pub add: u64,
    pub del: u64,
    pub paths: Vec<String>,
}

/// The line's commits with what each changed, and no patch (R17): what a task made is read from
/// them. `at` is where this reading is, as [`line`]'s.
pub struct Commits {
    pub at: DiffAt,
    pub commits: Vec<(Named, Changed)>,
    pub more_commits: bool,
}

pub fn commits(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, id: &LineId) -> Result<Commits, Error> {
    let code = b.read(|v| code(b, v, c, me, data, id))?;
    let (from, to) = ends(&code, id)?;
    let (commits, more_commits) = newest(&code.repo, id, &from, &to)?;
    let each = scan::what_each_changed(&code.repo, &commits).map_err(|e| unreadable(id, e))?;
    let mut room = COMMIT_PATHS;
    let commits = commits.into_iter().zip(each).map(|(n, files)| {
        let (add, del) = files.iter().fold((0, 0), |(a, d), f| (a + u64::from(f.add), d + u64::from(f.del)));
        let count = files.len();
        let paths: Vec<String> = files.into_iter().take(if n.merge { 0 } else { room }).map(|f| f.path).collect();
        room -= paths.len();
        (n, Changed { files: count, add, del, paths })
    });
    Ok(Commits { commits: commits.collect(), at: DiffAt { from, to, given: 0 }, more_commits })
}

/// The full id of the commit of `task`'s line whose id begins with `begins`, for its link (T21,
/// W40): an id's digits alone, never a name git would follow.
pub fn commit_of(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, task: &TaskId, begins: &str) -> Result<String, Error> {
    let (line, code) = b.read(|v| {
        let line = work::line_to_link(b, v, c, task)?;
        let code = code(b, v, c, me, data, &line)?;
        Ok::<_, Error>((line, code))
    })?;
    if !(4..=64).contains(&begins.len()) || !begins.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Error::Invalid(Why::new("commit.which", "which commit? give its id, or its first 4 digits or more, in lowercase")));
    }
    let (from, to) = ends(&code, &line)?;
    let hash = scan::resolve(&code.repo, begins).ok().filter(|h| h.starts_with(begins));
    match hash {
        Some(h) if scan::in_range(&code.repo, &from, &to, &h).map_err(|e| unreadable(&line, e))? => Ok(h),
        _ => Err(not_in_line(&line, begins)),
    }
}

fn not_in_line(id: &LineId, commit: &str) -> Error {
    Error::Missing(Why::new("diff.not_in_line", format!("{commit} is not one of line {id}'s commits")).with("line", id).with("commit", &commit))
}

/// One changed file of a reading (`at`: its two commits, its files given ignored), with git's
/// patch of it in which every line is context: the code view's "show" between hunks and its
/// whole file (page.md 5.2), one read per file. R17 as [`line`]; a path that is not one of the
/// reading's changed files, among the names that are git's bytes as they are, is not read; a
/// side over the size limit of a text makes it `omitted` (`scan::whole`).
#[allow(clippy::too_many_arguments)]
pub fn whole(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, id: &LineId, commit: Option<&str>, at: &DiffAt, path: &str) -> Result<FilePatch, Error> {
    let code = b.read(|v| code(b, v, c, me, data, id))?;
    let repo = code.repo.as_path();
    let entries = changed(repo, id, &at.from, &at.to, commit)?;
    // Among the names as they are: a name that is not UTF-8 may read, its bytes replaced, as another's.
    let k = entries.iter().position(|e| e.exact && e.path == path).ok_or_else(|| Error::Missing(Why::new("diff.not_changed", format!("{path:?} is not a changed file of line {id}'s reading")).with("line", id).with("path", &path)))?;
    scan::whole(repo, diffed(&at.from, &at.to, commit), &entries, k).map_err(|e| unreadable(id, e))
}

/// The first of `entries` that make at most [`TREE_ROWS`] rows of the tree: each a row, and
/// each folder of its path not opened before it.
fn listed(entries: Vec<scan::Raw>) -> Vec<(String, String)> {
    let mut folders = std::collections::HashSet::new();
    let mut rows = 0;
    let mut out = Vec::new();
    for e in entries {
        let opened: Vec<&str> = e.path.match_indices('/').map(|(k, _)| &e.path[..=k]).filter(|f| !folders.contains(*f)).collect();
        rows += opened.len() + 1;
        if rows > TREE_ROWS {
            break;
        }
        folders.extend(opened.into_iter().map(str::to_string));
        out.push((e.path, e.status));
    }
    out
}

/// The refusal of a line's code git could not read here.
fn unreadable(id: &LineId, e: scan::Error) -> Error {
    tracing::warn!(line = %id, error = %e, "a line's code could not be read");
    if let scan::Error::GitTooOld { found, required } = &e {
        return Error::Invalid(Why::new("diff.git_too_old", e.to_string()).with("found", found).with("required", required));
    }
    Error::Invalid(Why::new("diff.unreadable", format!("line {id}'s code cannot be read here: its repository, its branch or its base is not there")).with("line", id))
}

/// The changed files of a reading: from `from` to `to`, or the one `commit`'s own. A commit is
/// of the line when it is in the line's range, however old: the range decides, not the
/// commits listed. Its change is read as git reads one commit's.
fn changed(repo: &Path, id: &LineId, from: &str, to: &str, commit: Option<&str>) -> Result<Vec<scan::Raw>, Error> {
    match commit {
        None => scan::changed(repo, from, to),
        Some(h) => {
            if !scan::in_range(repo, from, to, h).map_err(|e| unreadable(id, e))? {
                return Err(not_in_line(id, h));
            }
            scan::changed_in(repo, h)
        }
    }
    .map_err(|e| unreadable(id, e))
}

fn diffed<'a>(from: &'a str, to: &'a str, commit: Option<&'a str>) -> Diffed<'a> {
    match commit {
        None => Diffed::Range { from, to },
        Some(h) => Diffed::Commit(h),
    }
}

/// Where a line's code is read here, and against what.
struct Code {
    /// The repository's base place on this machine.
    repo: PathBuf,
    /// The line's base; what the repository's HEAD is when the line names none.
    base: String,
    branch: String,
}

/// R17 for the line, and where its code is: on the line's team's machine, which is this
/// one, at its repository's place here. A line that names no repository and branch
/// produces no code.
fn code(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, id: &LineId) -> Result<Code, Error> {
    let p = c.principal(view)?;
    let line = work::line(b, view, id)?.ok_or_else(|| not_found("line", id))?;
    let intent = work::intent(b, view, &line.intent)?.ok_or_else(|| not_found("intent", &line.intent))?;
    authorize(&p, Action::ReadDiff, &Target::intent(&intent.project, &intent.id))?;
    let (Some(repository), Some(branch)) = (&line.repository, &line.branch) else {
        return Err(Error::Invalid(Why::new("diff.no_code", format!("line {id} produces no code: it names no repository and branch")).with("line", id)));
    };
    let r = projects::repository(b, view, repository)?.ok_or_else(|| not_found("repository", repository))?;
    let places = (intent.machine.as_ref() == Some(me)).then(|| projects::places(data, &r, me)).flatten();
    let places = places.ok_or_else(|| Error::Invalid(Why::new("diff.elsewhere", format!("line {id}'s code is not on this machine: on one machine it is not read")).with("line", id)))?;
    Ok(Code { repo: places.base, base: line.base.unwrap_or_else(|| "HEAD".into()), branch: branch.clone() })
}

pub(super) fn not_found(what: &str, id: &impl std::fmt::Display) -> Error {
    Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", id))
}
