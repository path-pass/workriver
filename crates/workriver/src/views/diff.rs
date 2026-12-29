//! `lines/{id}/diff` (R17; page.md 5.2 and 21.3's A5a): a line's change against its base, or
//! one commit of it, and the line's commits, read by `workriver-scan` in this service's copy of
//! its repository (machines.md 5), whatever machine the line's team is on. **There is no other
//! place it is read at**, and nothing of the copy is touched before R17 is asked ([`code`]).
//!
//! **One reading is one snapshot** (rule 4): it is read between two commits, where the line's
//! branch meets its base and the branch's tip, the pair the copy holds at the first page; a
//! position carries both, so going on reads the same diff whatever is pushed since, and a new
//! reading sees it: no commit that was copied is forgotten. With the two commits fixed, the list
//! of changed files is the same on every read: a position names the place in it reached (an
//! ordinal, in git's order), never a path.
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

use workriver_scan::mirror::{self, Definition, Held, Holds, Pair, Reason};
use workriver_scan::{self as scan, Diffed, FilePatch, Named};
use crate::store::Sqlite;
use workriver_unit::Backend;

use super::View;
use crate::access::{Action, Caller, Error, Target, Who, Why, authorize};
use crate::code::Disk;
use crate::ids::{LineId, MachineId, RepositoryId, TaskId};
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
    /// The id of the pair read: another one is newer code.
    pub pair: String,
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
    /// The first page's: the pair; the line's newest commits between `from` and `to`, newest
    /// first, at most [`COMMITS_LISTED`] and none that is at the cut of a shallow clone, and
    /// whether older ones are not listed; and the reading's changed files, in its order, by
    /// their paths and states, up to [`TREE_ROWS`] rows of the tree, and how many more. None on
    /// a page read on from a position.
    pub listed: Option<Listed>,
    /// The changed files with git's patch of each: from `from` to `to`, or the commit's own.
    pub files: Vec<FilePatch>,
    /// Where the next page goes on from; none at the end.
    pub next: Option<DiffAt>,
}

/// The line's diff as the caller may read it (R17), from `at` on: the whole line's, or the
/// one `commit` of it (an id); up to `limit` files (the entry clamps it to
/// [`FILES_PER_PAGE`]) within [`PAGE_BYTES`].
pub fn line(b: &Sqlite, c: &Caller<'_, Sqlite>, mirrors: &Copies<'_>, id: &LineId, commit: Option<&str>, at: Option<&DiffAt>, limit: u32) -> Result<Diff, Error> {
    let code = b.read(|v| code(b, v, c, id))?;
    let (pair, from, to) = match at {
        Some(a) => (None, a.from.clone(), a.to.clone()),
        None => {
            let (pair, from, to) = code.ends(mirrors)?;
            (Some(pair), from, to)
        }
    };
    let repo = &code.copy(mirrors)?;
    let entries = changed(repo, &code, &from, &to, commit)?;
    let given = at.map_or(0, |p| p.given) as usize;
    // A position past the end of the list it names is not one of its places (rule 4).
    entries.get(given..).ok_or_else(|| Error::Invalid(Why::new("position.invalid", "the row this position was read up to is no longer in this list: read the list again from its start")))?;
    let of = diffed(&from, &to, commit);
    let items = scan::patches(repo, of, &entries, given, limit as usize, PAGE_BYTES).map_err(|e| code.unreadable(e))?;
    let reached = given + items.len();
    let total = entries.len();
    let next = (reached < entries.len()).then(|| DiffAt { from: from.clone(), to: to.clone(), given: reached as u64 });
    let listed = match pair {
        None => None,
        Some(pair) => {
            let (commits, more_commits) = code.newest(repo, &from, &to)?;
            let paths = listed(entries);
            let more_paths = total - paths.len();
            Some(Listed { pair, commits, more_commits, paths, more_paths })
        }
    };
    Ok(Diff { from, to, commit: commit.map(str::to_string), listed, files: items, next })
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

pub fn commits(b: &Sqlite, c: &Caller<'_, Sqlite>, mirrors: &Copies<'_>, id: &LineId) -> Result<Commits, Error> {
    let code = b.read(|v| code(b, v, c, id))?;
    let (_, from, to) = code.ends(mirrors)?;
    let repo = &code.copy(mirrors)?;
    let (commits, more_commits) = code.newest(repo, &from, &to)?;
    let each = scan::what_each_changed(repo, &commits).map_err(|e| code.unreadable(e))?;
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
/// W40), and whether that was checked: an id's digits alone, looked for among the line's
/// commits, never a name git would follow. A commit made in this turn has not arrived: a full id
/// the copy does not have is taken as it is, unchecked, and shown only once it is the line's.
pub fn commit_of(b: &Sqlite, c: &Caller<'_, Sqlite>, mirrors: &Copies<'_>, task: &TaskId, begins: &str) -> Result<(String, bool), Error> {
    let code = b.read(|v| code(b, v, c, &work::line_to_link(b, v, c, task)?))?;
    let which = || Error::Invalid(Why::new("commit.which", "which commit? give its id, or its first 4 digits or more, in lowercase"));
    if !(4..=64).contains(&begins.len()) || !begins.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(which());
    }
    let full = matches!(begins.len(), 40 | 64);
    let held = code.held(mirrors)?;
    let repo = &code.copy(mirrors)?;
    let mut found = match held {
        None => vec![],
        Some((_, from, to)) => scan::begin_with(repo, &from, &to, begins).map_err(|e| code.unreadable(e))?,
    };
    // Of the repository's copy, whichever line brought it there; with no copy it is in none.
    let absent = full && found.is_empty() && match mirror::format_of(repo) {
        Err(Reason::NoMirror) => true,
        there => {
            there.map_err(|why| code.unreadable(why.into()))?;
            !scan::has(repo, begins).map_err(|e| code.unreadable(e))?
        }
    };
    match found.len() {
        1 => Ok((found.remove(0), true)),
        0 if absent => Ok((begins.to_string(), false)),
        0 if full => Err(not_in_line(&code.line, begins, "")),
        0 => Err(not_in_line(&code.line, begins, " that have arrived. One made in this turn arrives once the turn has ended: give its full id to link it now")),
        _ => Err(which()),
    }
}

fn not_in_line(id: &LineId, commit: &str, which: &str) -> Error {
    Error::Missing(Why::new("diff.not_in_line", format!("{commit} is not one of line {id}'s commits{which}")).with("line", id).with("commit", &commit))
}

/// One changed file of a reading (`at`: its two commits, its files given ignored), with git's
/// patch of it in which every line is context: the code view's "show" between hunks and its
/// whole file (page.md 5.2), one read per file. R17 as [`line`]; a path that is not one of the
/// reading's changed files, among the names that are git's bytes as they are, is not read; a
/// side over the size limit of a text makes it `omitted` (`scan::whole`).
pub fn whole(b: &Sqlite, c: &Caller<'_, Sqlite>, mirrors: &Copies<'_>, id: &LineId, commit: Option<&str>, at: &DiffAt, path: &str) -> Result<FilePatch, Error> {
    let code = b.read(|v| code(b, v, c, id))?;
    let repo = &code.copy(mirrors)?;
    let entries = changed(repo, &code, &at.from, &at.to, commit)?;
    // Among the names as they are: a name that is not UTF-8 may read, its bytes replaced, as another's.
    let k = entries.iter().position(|e| e.exact && e.path == path).ok_or_else(|| Error::Missing(Why::new("diff.not_changed", format!("{path:?} is not a changed file of line {id}'s reading")).with("line", id).with("path", &path)))?;
    scan::whole(repo, diffed(&at.from, &at.to, commit), &entries, k).map_err(|e| code.unreadable(e))
}

/// What there is of a line's code beside the code itself.
pub struct Copied {
    /// What the copy holds for the line now, or why that cannot be told.
    pub holds: Result<Holds, Reason>,
    /// How the line is defined now: a pair of another definition is the code from before.
    pub of: Definition,
    /// The machine the line's intent is on.
    pub machine: Option<projects::Machine>,
    /// The name of the machine the copies are on.
    pub here: String,
    /// The caller is the user, who alone is given git's own words.
    pub user: bool,
}

/// R17 as [`line`]: the same callers, asked before anything else.
pub fn copied(b: &Sqlite, c: &Caller<'_, Sqlite>, mirrors: &Copies<'_>, id: &LineId) -> Result<Copied, Error> {
    let (code, machine, user) = b.read(|v| {
        let code = code(b, v, c, id)?;
        let machine = code.machine.as_ref().map(|m| projects::machine(b, v, m)).transpose()?.flatten();
        Ok::<_, Error>((code, machine, matches!(c.principal(v)?.who(), Who::User)))
    })?;
    let holds = code.holds(mirrors);
    if let Err(why) = &holds { tracing::warn!(line = %id, repository = %code.repository, ?why, "the copy of a line's code could not be read"); }
    Ok(Copied { holds, of: code.of, machine, here: code.here, user })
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

/// The changed files of a reading: from `from` to `to`, or the one `commit`'s own. A commit is
/// of the line when it is in the line's range, however old: the range decides, not the
/// commits listed. Its change is read as git reads one commit's.
fn changed(repo: &Path, code: &Code, from: &str, to: &str, commit: Option<&str>) -> Result<Vec<scan::Raw>, Error> {
    let id = &code.line;
    match commit {
        None => scan::changed(repo, from, to),
        Some(h) => {
            if !scan::in_range(repo, from, to, h).map_err(|e| code.unreadable(e))? {
                return Err(not_in_line(id, h, ""));
            }
            // git would answer with every file there is, as one the commit added.
            if mirror::cuts(repo, h).map_err(|why| code.unreadable(why.into()))?.iter().any(|cut| cut == h) {
                return Err(Error::Invalid(Why::new("diff.at_the_cut", format!("the copy does not have the commit before {h}: what it changed by itself cannot be shown")).with("line", id).with("commit", h)));
            }
            scan::changed_in(repo, h)
        }
    }
    .map_err(|e| code.unreadable(e))
}

fn diffed<'a>(from: &'a str, to: &'a str, commit: Option<&'a str>) -> Diffed<'a> {
    match commit {
        None => Diffed::Range { from, to },
        Some(h) => Diffed::Commit(h),
    }
}

/// A line that produces code, for a caller who may read it.
struct Code {
    line: LineId,
    repository: RepositoryId,
    of: Definition,
    machine: Option<MachineId>,
    /// The name of the machine the copies are on, whose git reads them.
    here: String,
}

/// The copies as a read sees them.
pub struct Copies<'a> {
    pub disk: &'a Disk,
    /// Told of a repository whose copy is not there: its machines may have to bring it again.
    pub missing: &'a dyn Fn(&RepositoryId),
}

impl Code {
    /// What the copy of the repository holds for the line. With no copy, nothing.
    fn holds(&self, mirrors: &Copies<'_>) -> Result<Holds, Reason> {
        match mirrors.disk.copy(&self.repository).and_then(|copy| mirror::pair(&copy, self.line.as_str())) {
            Err(Reason::NoMirror) => {
                (mirrors.missing)(&self.repository);
                Ok(Holds::Nothing)
            }
            holds => holds,
        }
    }

    fn copy(&self, mirrors: &Copies<'_>) -> Result<PathBuf, Error> {
        mirrors.disk.copy(&self.repository).map_err(|why| self.unreadable(why.into()))
    }

    /// [`Code::held`], or the refusal of a line whose code has not arrived.
    fn ends(&self, mirrors: &Copies<'_>) -> Result<(String, String, String), Error> {
        let id = &self.line;
        self.held(mirrors)?.ok_or_else(|| Error::Invalid(Why::new("diff.not_arrived", format!("no code of line {id} has arrived yet from the machine it is on")).with("line", id)))
    }

    /// The pair the copy holds for the line: its id, where the branch meets its base, the
    /// branch's tip. Of a line merged since, the last with a change to show. None before any
    /// code of it arrived.
    fn held(&self, mirrors: &Copies<'_>) -> Result<Option<(String, String, String)>, Error> {
        let id = &self.line;
        let Held { id: name, pair } = match self.holds(mirrors) {
            Ok(Holds::Pair(held)) => held,
            Ok(Holds::Nothing) => return Ok(None),
            Ok(Holds::Unreadable { .. }) => return Err(self.unreadable(scan::Error::Git("what the copy holds for it is no pair of commits".into()))),
            Err(why) => return Err(self.unreadable(why.into())),
        };
        let Pair { head, base, of } = pair;
        let from = base.ok_or_else(|| Error::Invalid(Why::new("diff.no_base", format!("line {id}'s branch {} never meets its base {}", of.branch, of.base.as_deref().unwrap_or("HEAD"))).with("line", id)))?;
        Ok(Some((name, from, head)))
    }

    /// The commits of a reading, at most [`COMMITS_LISTED`] and none at the cut of a shallow
    /// clone, and whether older ones are not listed.
    fn newest(&self, repo: &Path, from: &str, to: &str) -> Result<(Vec<Named>, bool), Error> {
        let mut commits = scan::newest(repo, from, to, COMMITS_LISTED + 1).map_err(|e| self.unreadable(e))?;
        let cuts = mirror::cuts(repo, to).map_err(|why| self.unreadable(why.into()))?;
        let found = commits.len();
        commits.truncate(COMMITS_LISTED);
        commits.retain(|c| !cuts.contains(&c.hash));
        let more = commits.len() < found;
        Ok((commits, more))
    }

    /// The refusal of the line's code when its copy could not be read. What was wrong goes to
    /// the log: it can be git's own words and this machine's paths.
    fn unreadable(&self, e: scan::Error) -> Error {
        let id = &self.line;
        tracing::warn!(line = %id, repository = %self.repository, error = %e, "a line's code could not be read");
        Error::Invalid(match &e {
            scan::Error::NoGit => Why::new("diff.no_git", e.to_string()).with("machine", &self.here).with("required", scan::REQUIRED),
            scan::Error::GitTooOld { found, required } => Why::new("diff.git_too_old", e.to_string()).with("machine", &self.here).with("found", found).with("required", required),
            _ => Why::new("diff.unreadable", format!("the copy of line {id}'s code could not be read")).with("line", id),
        })
    }
}

/// R17 for the line, asked first: nothing else is said of it, or looked at, for one who may not
/// read its code. A line that names no repository and branch produces none.
fn code(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &LineId) -> Result<Code, Error> {
    let p = c.principal(view)?;
    let line = work::line(b, view, id)?.ok_or_else(|| not_found("line", id))?;
    let intent = work::intent(b, view, &line.intent)?.ok_or_else(|| not_found("intent", &line.intent))?;
    authorize(&p, Action::ReadDiff, &Target::intent(&intent.project, &intent.id))?;
    let (Some(repository), Some(branch)) = (line.repository, line.branch) else {
        return Err(Error::Invalid(Why::new("diff.no_code", format!("line {id} produces no code: it names no repository and branch")).with("line", id)));
    };
    let here = projects::here(b, view)?.map(|m| m.name).unwrap_or_default();
    Ok(Code { line: line.id, repository, of: Definition { branch, base: line.base }, machine: intent.machine, here })
}

pub(super) fn not_found(what: &str, id: &impl std::fmt::Display) -> Error {
    Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", id))
}
