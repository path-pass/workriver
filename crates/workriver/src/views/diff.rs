//! `lines/{id}/diff` (R17; page.md 5.2 and 21.3's A5a): a line's change against its base, or
//! one commit of it, and the line's commits, read by `workriver-scan` at its repository's
//! place on this machine (`projects::places`: P11, on one machine the same function locally).
//!
//! **One reading is one snapshot** (rule 4): it is read between two commits, where the line's
//! branch meets its base and the branch's tip, resolved by the first page; a position carries
//! both, so going on reads the same diff however the branch moved since, and a new reading
//! sees the move. Its files are paged in git's order.

use std::path::{Path, PathBuf};

use workriver_scan::{self as scan, FileChange, Named, Runner};
use workriver_store::Sqlite;
use workriver_unit::Backend;

use super::View;
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids::{LineId, MachineId};
use crate::projects;
use crate::work::{self, Page, anchor_gone};

/// How many files a page holds at most (page.md 14.1: a large diff is paged by file).
pub const FILES_PER_PAGE: u32 = 50;

/// Where a reading of a line's diff is: the two commits it is read between, and the path of
/// the last file given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffAt {
    pub from: String,
    pub to: String,
    pub path: String,
}

/// A page of a line's diff.
pub struct Diff {
    /// Where the line's branch meets its base (`base...head`), and the branch's tip.
    pub from: String,
    pub to: String,
    /// The one commit read, when one was asked for.
    pub commit: Option<String>,
    /// The line's commits between `from` and `to`, newest first.
    pub commits: Vec<Named>,
    /// The changed files with their texts: from `from` to `to`, or the commit's against its
    /// first parent.
    pub files: Page<FileChange, DiffAt>,
}

/// The line's diff as the caller may read it (R17), from `at` on: the whole line's, or the
/// one `commit` of it; up to `limit` files (the entry clamps it to [`FILES_PER_PAGE`]).
#[allow(clippy::too_many_arguments)]
pub fn line(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, data: &Path, id: &LineId, commit: Option<&str>, at: Option<&DiffAt>, limit: u32) -> Result<Diff, Error> {
    let code = b.read(|v| code(b, v, c, me, data, id))?;
    let git = Runner::Local;
    let repo = code.repo.as_path();
    let (from, to) = match at {
        Some(a) => (a.from.clone(), a.to.clone()),
        None => {
            let to = scan::resolve(&git, repo, &code.branch).map_err(unreadable)?;
            let from = scan::merge_base(&git, repo, &code.base, &to).map_err(unreadable)?.ok_or_else(|| Error::Invalid(Why::new("diff.no_base", format!("line {id}'s branch {} never meets its base {}", code.branch, code.base)).with("line", id)))?;
            (from, to)
        }
    };
    let mut commits = scan::names(&git, repo, &from, &to).map_err(unreadable)?;
    commits.reverse();
    // ponytail: every page reads the whole diff's texts and keeps its window; read only the
    // window's texts if a diff of thousands of files is ever walked page by page.
    let files = match commit {
        None => scan::diff(&git, repo, &from, &to).map_err(unreadable)?,
        Some(h) => {
            let one = commits.iter().find(|n| n.hash == h).ok_or_else(|| Error::Missing(Why::new("diff.not_in_line", format!("{h} is not a commit of line {id}")).with("line", id).with("commit", h)))?;
            scan::commits(&git, repo, std::slice::from_ref(&one.hash)).map_err(unreadable)?.into_iter().flat_map(|c| c.files).collect()
        }
    };
    let start = match at {
        None => 0,
        Some(a) => files.iter().position(|f| f.path == a.path).ok_or_else(anchor_gone)? + 1,
    };
    let files = Page::cut(files.into_iter().skip(start).collect(), limit, |f| DiffAt { from: from.clone(), to: to.clone(), path: f.path.clone() });
    Ok(Diff { from, to, commit: commit.map(str::to_string), commits, files })
}

/// Where a line's code is read here, and against what.
struct Code {
    /// The repository's base place on this machine.
    repo: PathBuf,
    /// The line's base; what the repository's HEAD is when the line names none.
    base: String,
    branch: String,
}

/// R17 for the line, and where its code is: on the line's team's machine (P11), which is
/// this one, at its repository's place here. A line that names no repository and branch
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

fn not_found(what: &str, id: &impl std::fmt::Display) -> Error {
    Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", id))
}

/// What git could not read at the line's place (the branch or the base is not there, the
/// place is not a repository): refused with git's words.
fn unreadable(e: scan::Error) -> Error {
    Error::Invalid(Why::new("diff.unreadable", format!("the line's code cannot be read here: {e}")))
}
