//! What the code view reads from git: what changed between two commits, git's own patch of
//! it, and the commits of a range; and the mirror it is read from when the work ran on another
//! machine ([`mirror`]). Plain `git` processes on this machine.
mod history;
pub mod mirror;
mod runner;

pub use history::*;
pub use runner::{GitHere, REQUIRED, git_version};
use runner::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Git was not found on this machine. Reading code requires Git {REQUIRED} or newer.")]
    NoGit,
    #[error("This machine has Git {found}. Reading code requires Git {required} or newer.")]
    GitTooOld { found: String, required: &'static str },
    #[error("{0}")]
    Git(String),
    #[error("cannot run git: {0}")]
    Io(#[from] std::io::Error),
}

/// A copy that could not be read, for what reads it like any repository.
impl From<mirror::Reason> for Error {
    fn from(why: mirror::Reason) -> Error {
        match why {
            mirror::Reason::NoGit => Error::NoGit,
            mirror::Reason::GitTooOld { found, .. } => Error::GitTooOld { found, required: REQUIRED },
            why => Error::Git(format!("{why:?}")),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests;
