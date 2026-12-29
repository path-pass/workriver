// A repository's history as the code view reads it, by commit ids alone: (commits.rs) what
// changed between two commits and the commits of a range, (patch.rs) git's own patch of a part
// of a change.
use serde::Serialize;

mod commits;
mod patch;

pub use commits::*;
pub use patch::*;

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
