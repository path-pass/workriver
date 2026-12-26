//! What the code view reads from git: what changed between two commits, git's own patch of
//! it, and the commits of a range; and the mirror it is read from when the work ran on another
//! machine ([`mirror`]). Plain `git` processes on this machine.
mod history;
pub mod mirror;
mod runner;

pub use history::*;
use runner::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This machine has Git {found}. Reading code requires Git {required} or newer.")]
    GitTooOld { found: String, required: &'static str },
    #[error("{0}")]
    Git(String),
    #[error("cannot run git: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests;
