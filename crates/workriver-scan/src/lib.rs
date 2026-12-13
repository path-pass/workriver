//! What the code view reads from git: what changed between two commits, git's own patch of
//! it, and the commits of a range. Plain `git` processes, here or over ssh.
mod history;
mod runner;

pub use history::*;
pub use runner::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Git(String),
    #[error("cannot run git: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests;
