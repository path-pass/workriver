// The mirror of a repository: a bare repository at the data service that holds, for each line,
// where its branch is and where that meets its base. A machine looks at a repository's place and
// pushes what it found; the data service makes the mirror and reads it.
//
// **One ref a line**, at a commit written here that names both ends (a *pair*): a reader gets
// the two from one lookup, and one id says whether either moved. Git does the transfer, and its
// lease refuses a push made from an older state.
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long each git of a look and of a mirror's read may take.
pub const LOOK_LIMIT: Duration = Duration::from_secs(30);
/// How long a push may take: the first one sends a repository's whole history.
pub const PUSH_LIMIT: Duration = Duration::from_secs(60 * 60);

/// A repository's object format. A mirror takes only its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Sha1,
    Sha256,
}

/// Why something of a mirror could not be done, for a person to read in their own language.
/// Only `Refused` and `Other` hold git's own text: bounded, on one line, with no path in it, and
/// still another machine's text, never put into a message to an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Reason {
    /// The directory the mirrors are in is not there. It is never made here.
    NoRoot,
    /// There is no mirror at that path.
    NoMirror,
    /// The mirror is of the other object format.
    OtherFormat,
    /// The line's base names no commit in the repository.
    NoBase,
    /// The repository lacks objects its partial clone left at the remote.
    Partial,
    TimedOut,
    NoGit,
    GitTooOld { found: String, required: String },
    /// Git would not take the push, in its own words.
    Refused { detail: String },
    Other { detail: String },
}

/// A line as its row defines it. A line with no base is read against the repository's `HEAD`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Definition {
    pub branch: String,
    pub base: Option<String>,
}

/// Both ends of a line's change, as full commit ids, and the definition they were found by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub head: String,
    /// Where the branch meets its base; none when they share no history.
    pub base: Option<String>,
    pub of: Definition,
}

/// A pair in a mirror and its id: the value the line's ref has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub id: String,
    pub pair: Pair,
}

/// What a mirror holds for a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    Nothing,
    Pair(Held),
    /// The line's ref is there and is not a pair as [`push`] writes one. `id` is its value, which
    /// a push must still name to replace it.
    Unreadable { id: String },
}

/// What a look found of one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// The branch is not made yet, or is gone: nothing to push, and no failure.
    NoBranch,
    Pair(Pair),
    Failed(Reason),
}

/// One look at a repository's place: its format, and each line asked for, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub format: Format,
    pub lines: Vec<Seen>,
}

/// What became of a push.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// The mirror holds the pair; its id is what the next push of the line expects.
    Done { id: String },
    /// The line's ref is not what was expected: someone else moved it. Nothing changed.
    Stale,
    /// Nothing changed, for this reason ([`Reason::NoMirror`] among them).
    Failed(Reason),
    /// Git was ended or said nothing of the ref: whether the mirror moved is not known.
    Unknown(Reason),
}

/// Makes the mirror `<root>/<id>.git` of `format`, empty. `root` is an absolute path of a
/// directory that is there; nothing above the mirror is ever made. It is made aside, its settings
/// read back, and renamed into place, so a mirror found by its name is whole. One that is there
/// already is left as it is: `OtherFormat` when it is not of `format`. **One call at a time per
/// `id`**: the caller sees to it.
pub fn make(root: &Path, id: &str, format: Format) -> Result<(), Reason> {
    let _ = (root, id, format);
    todo!()
}

/// The format of the mirror at `mirror`; `NoMirror` when none is there.
pub fn format_of(mirror: &Path) -> Result<Format, Reason> {
    let _ = mirror;
    todo!()
}

/// Where each of `lines` is in the repository at `place`. An error is of the whole place.
/// Nothing is written there and no program its configuration names is started.
pub fn look(place: &Path, lines: &[Definition]) -> Result<Look, Reason> {
    let _ = (place, lines);
    todo!()
}

/// Pushes `pair` of the repository at `place` as line `line`'s into `mirror`, if the line's ref
/// there is `expected` now (none: the line has no ref yet). `own` is a git directory of
/// workriver's own for this repository, made here when missing. **It is kept between pushes**:
/// with a new one git sends the whole history again. One push at a time per `own`.
pub fn push(own: &Path, place: &Path, mirror: &Path, line: &str, pair: &Pair, expected: Option<&str>) -> Pushed {
    let _ = (own, place, mirror, line, pair, expected);
    todo!()
}

/// What `mirror` holds for `line`: from one lookup, and checked, so never half of two pushes.
pub fn pair(mirror: &Path, line: &str) -> Result<Holds, Reason> {
    let _ = (mirror, line);
    todo!()
}

/// What `mirror` holds, by line id. A line it holds nothing for is not in it.
pub fn pairs(mirror: &Path) -> Result<Vec<(String, Holds)>, Reason> {
    let _ = mirror;
    todo!()
}

/// The commits at which the history in `mirror` was cut (a shallow clone's push). Git reads such
/// a commit as one with no parent, so its own change cannot be told.
pub fn cuts(mirror: &Path) -> Result<Vec<String>, Reason> {
    let _ = mirror;
    todo!()
}

impl Pair {
    /// Whether this pair, just seen, is to be pushed over `held`. Not when it is the same. Nor
    /// when the branch has met its base at its own head since (a merge) and `held` is the same
    /// head under the same definition with a change to show: the last change seen stays.
    pub fn replaces(&self, held: Option<&Pair>) -> bool {
        let empty = |p: &Pair| p.base.as_ref() == Some(&p.head);
        held.is_none_or(|h| h != self && !(empty(self) && !empty(h) && h.head == self.head && h.of == self.of))
    }
}
