//! The code of the lines, copied to the data service (machines.md 5): what each machine is
//! asked to copy, and where the copies are. Owns no table: a list is of `work`'s and
//! `projects`' rows and of what the mirrors hold now. The link gives a machine its list
//! (`link::server::lines`).
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use workriver_scan::mirror::{self, Definition, Format, Holds, Reason};
use workriver_sidecar::dir::{Policy, private};
use workriver_unit::Fault;

use crate::ids::{LineId, MachineId, ProjectId, RepositoryId};
use crate::projects::{self, ProjectsStore, RepositoryState, Source};
use crate::work::{self, LineState, WorkStore};

mod card;
pub use card::{CARD_WITHIN, Git, Taken};

/// How long a line that ended is still listed when no look has succeeded since: its last
/// commits can be on a machine that was away (machines.md 5.2).
pub const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// When a mirror that could not be read is read again.
pub const AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);
/// The least time between two passes over the machines' lists, whatever asks for them.
pub const PACE: Duration = Duration::from_secs(1);
/// The most a list may have, in bytes: some 20,000 lines. It shares the link with orders and
/// messages, and a frame over the link's own bound would end it.
pub const LIST_MOST: usize = 8 << 20;

/// What a machine is to copy, whole each time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    /// Counts the lists of one link, from 1. An answer names the one it was looked for by.
    pub number: u64,
    pub repositories: Vec<Listed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub id: String,
    /// With the name, where a repository with a remote is on that machine, under its own data
    /// directory.
    pub project: String,
    pub name: String,
    /// Where it is, when it is a path of that machine.
    pub path: Option<String>,
    pub mirror: PathBuf,
    /// None: there is no mirror yet, and the machine answers with the format it needs.
    pub format: Option<Format>,
    pub lines: Vec<ListedLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedLine {
    pub line: String,
    pub of: Definition,
    /// Which end it is, for a line that ended: compared for equality, never read.
    pub ended: Option<String>,
    /// What the mirror holds for it: what the next push names as the state it replaces.
    pub held: Holds,
}

/// What a machine answers a list with. Nothing in it is believed beyond the list it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The number of the list the look was made by.
    pub list: u64,
    pub result: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// A look at the line succeeded, and the mirror holds what it found. `ended` is the list's:
    /// a line can have ended again since, on another commit.
    Arrived {
        line: String,
        ended: Option<String>,
        /// The head of the change the mirror holds, where the look found it in the line's base.
        /// Left out when there is none to tell of, as a machine service from before it does.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        merged: Option<String>,
    },
    /// There is no mirror to push to; this is the repository's format.
    NoMirror { repository: String, format: Format },
    /// The mirror does not hold what the list said, or that is not known: nothing more is
    /// pushed for the line until the next list.
    Stale { line: String },
    Failed { line: String, reason: Reason },
}

/// The directory of the mirrors. A seam: the tests of the list stand in for it.
pub trait Mirrors: Send + Sync {
    fn path(&self, repository: &RepositoryId) -> PathBuf;
    /// [`Reason::NoMirror`] when there is none, [`Reason::NoRoot`] when their directory is away.
    fn format(&self, repository: &RepositoryId) -> Result<Format, Reason>;
    /// Called for one repository at a time, and only when there is none.
    fn make(&self, repository: &RepositoryId, format: Format) -> Result<(), Reason>;
    fn pairs(&self, repository: &RepositoryId) -> Result<Vec<(String, Holds)>, Reason>;
}

/// The mirrors in one directory.
pub struct Disk {
    root: PathBuf,
    own: bool,
    card: card::Asked<Taken>,
}

impl Disk {
    /// The service's own place, in its data directory. It is made when it is first used, and used
    /// only while it is a directory of this account that only it may enter, and no link.
    pub fn own(root: PathBuf) -> Self { Self { root, own: true, card: card::Asked::new() } }

    /// One the user named: used as it is, also through a link, and never made.
    pub fn named(root: PathBuf) -> Self { Self { root, own: false, card: card::Asked::new() } }

    /// Where the copy of `repository` is, for one read of it.
    pub fn copy(&self, repository: &RepositoryId) -> Result<PathBuf, Reason> {
        self.checked().map(|()| self.path(repository))
    }

    /// Before each use: what is there can have changed since the last.
    fn checked(&self) -> Result<(), Reason> {
        if !self.own { return Ok(()) }
        private(&self.root, Policy::Check { create: true }).map(|_| ()).map_err(|why| {
            tracing::error!(%why, "the directory of the copies of the code cannot be used");
            Reason::NotOurs
        })
    }
}

impl Mirrors for Disk {
    fn path(&self, repository: &RepositoryId) -> PathBuf {
        self.root.join(format!("{repository}.git"))
    }

    fn format(&self, repository: &RepositoryId) -> Result<Format, Reason> {
        self.checked()?;
        mirror::format_of(&self.path(repository))
    }

    fn make(&self, repository: &RepositoryId, format: Format) -> Result<(), Reason> {
        self.checked()?;
        mirror::make(&self.root, repository.as_str(), format)
    }

    fn pairs(&self, repository: &RepositoryId) -> Result<Vec<(String, Holds)>, Reason> {
        self.checked()?;
        mirror::pairs(&self.path(repository))
    }
}

/// A repository with the lines of one machine that are copied, as the rows have them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub repository: RepositoryId,
    pub project: ProjectId,
    pub name: String,
    pub path: Option<String>,
    pub lines: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: LineId,
    pub of: Definition,
    pub ended: Option<End>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub at: SystemTime,
    /// Which end it is: each close has its own handoff, and a dropped line is not opened again.
    /// The time does not say it, for a clock can be set back.
    pub id: String,
}

impl Row {
    pub fn end(&self) -> Option<&str> { self.ended.as_ref().map(|end| end.id.as_str()) }
}

/// The lines of `machine` to copy at `now`, by repository. None of a machine that was removed,
/// nor of a repository that was removed or is on another machine only.
pub fn rows<B: WorkStore + ProjectsStore>(b: &B, view: &<B as workriver_unit::Backend>::View<'_>, machine: &MachineId, now: SystemTime) -> Result<Vec<Rows>, Fault> {
    let mut all: Vec<Rows> = Vec::new();
    if !projects::active(b, view, machine)? { return Ok(all) }
    for work::Copied { line, ended_at } in work::copied_lines(b, view, machine, now - KEPT_FOR)? {
        let id = line.repository;
        if all.last().is_none_or(|r| r.repository != id) {
            let Some(r) = projects::repository(b, view, &id)?.filter(|r| r.state == RepositoryState::Active) else { continue };
            let path = match r.source {
                Source::Remote { .. } => None,
                Source::Local { path, machine: on } if on == *machine => Some(path),
                Source::Local { .. } => continue,
            };
            all.push(Rows { repository: r.id, project: r.project, name: r.name, path, lines: Vec::new() });
        }
        let ended = ended_at.map(|at| End { at, id: match line.handoff {
            Some(handoff) if line.state == LineState::Closed => handoff.to_string(),
            _ => "dropped".into(),
        } });
        let row = Row { line: line.id, of: Definition { branch: line.branch, base: line.base }, ended };
        all.last_mut().expect("just pushed").lines.push(row);
    }
    Ok(all)
}

impl Rows {
    /// These lines with what `mirrors` hold for them now. The error is of the whole mirror:
    /// with no value to compare with, none of its lines could be pushed.
    pub fn listed(&self, mirrors: &dyn Mirrors) -> Result<Listed, Reason> {
        let format = match mirrors.format(&self.repository) {
            Ok(format) => Some(format),
            // Also while their directory is away: the machine then asks at each look, and the
            // first one after it is back finds or makes the mirror.
            Err(Reason::NoMirror | Reason::NoRoot) => None,
            Err(reason) => return Err(reason),
        };
        let mut held: HashMap<String, Holds> = match format {
            Some(_) => mirrors.pairs(&self.repository)?.into_iter().collect(),
            None => HashMap::new(),
        };
        Ok(Listed {
            id: self.repository.to_string(), project: self.project.to_string(), name: self.name.clone(),
            path: self.path.clone(), mirror: mirrors.path(&self.repository), format,
            lines: self.lines.iter().map(|l| ListedLine {
                line: l.line.to_string(), of: l.of.clone(), ended: l.end().map(str::to_owned),
                held: held.remove(l.line.as_str()).unwrap_or(Holds::Nothing),
            }).collect(),
        })
    }
}

#[cfg(test)]
mod tests;
