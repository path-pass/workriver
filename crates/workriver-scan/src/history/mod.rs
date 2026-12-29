// A repository's history as the code view reads it: a stored name turned into a commit id,
// (commits.rs) what changed between two commits and the commits of a range, (patch.rs) git's
// own patch of a part of a change.
use serde::Serialize;
use std::path::Path;

use crate::*;

mod commits;
mod patch;

pub use commits::*;
pub use patch::*;

/// The full hash `rev` names in `repo`; an error if it names no commit. **The one way a
/// stored ref (a branch, a base) reaches git**: after the end of options, so a name spelt as
/// an option is no commit, and every other call is given the id this verified.
pub fn resolve(repo: &Path, rev: &str) -> Result<String> {
    Ok(git(repo, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{rev}^{{commit}}")])?.trim().to_string())
}

/// Whether `rev` names a commit in `repo`.
pub(crate) fn has_rev(repo: &Path, rev: &str) -> bool {
    resolve(repo, rev).is_ok()
}

/// A commit as it is named and what it says, without its content.
#[derive(Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Named {
    pub hash: String,
    pub subject: String,
    #[serde(default)]
    pub author: String,
    /// ISO 8601 with offset: the author's date, which a rebase keeps.
    pub date: String,
    /// The value of a `Task:` trailer.
    pub task: Option<String>,
    /// It has more than one parent.
    #[serde(default)]
    pub merge: bool,
}
