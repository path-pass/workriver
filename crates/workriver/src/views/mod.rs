//! `views` (code.md 4.3, page.md 21.2; owns nothing): what one view of the page reads from
//! several owners, assembled in one read view from their read functions, one answer. A view
//! asks `access` once per part of its response (page.md 21.2 rule 1).
//!
//! One line a view.

use workriver_store::Sqlite;
use workriver_unit::Backend;

use crate::access::{Caller, Error};
use crate::ids::{IntentId, ProjectId};
use crate::merges::{self, MergeView};
use crate::projects::{self, ProjectView, Repository};
use crate::work::{self, Intent, Line, Team};

type View<'v> = <Sqlite as Backend>::View<'v>;

/// An addition of a response (rule 1): what the caller may read of it, or `None` when its row
/// refuses the caller, which leaves it out of the answer and refuses nothing else.
fn part<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(Error::NotAllowed(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `projects/{id}`: the project (R2), and its repositories (R2a).
pub struct ProjectParts {
    pub project: ProjectView,
    pub repositories: Option<Vec<Repository>>,
}

pub fn project(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &ProjectId) -> Result<ProjectParts, Error> {
    let project = projects::show_project(b, view, c, id)?;
    let repositories = part(projects::repositories(b, view, c, id))?;
    Ok(ProjectParts { project, repositories })
}

/// `intents/{id}`: the intent (R4); its team (R5), its lines (R6) and its merge requests
/// with their results (R9), each read whole (an intent's lines and requests are bounded:
/// 120 lines at most in the year set, page.md 14.1). The counts of its tasks by state (R7)
/// are A3b's.
pub struct IntentParts {
    pub intent: Intent,
    pub team: Option<Option<Team>>,
    pub lines: Option<Vec<Line>>,
    pub merges: Option<Vec<MergeView>>,
}

pub fn intent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &IntentId) -> Result<IntentParts, Error> {
    let intent = work::show_intent(b, view, c, id)?;
    let team = part(work::show_team(b, view, c, id))?;
    let lines = part(all(|at| work::lines(b, view, c, id, at.as_ref(), work::MOST_PER_PAGE)))?;
    let merges = part(all(|at| merges::of_intent(b, view, c, id, at.as_ref(), merges::MOST_PER_PAGE)))?;
    Ok(IntentParts { intent, team, lines, merges })
}

/// Every page of a read, from the first until one says it is the end (rule 4), in the one
/// view.
fn all<T, K>(mut read: impl FnMut(Option<K>) -> Result<work::Page<T, K>, Error>) -> Result<Vec<T>, Error> {
    let mut items = Vec::new();
    let mut at = None;
    loop {
        let page = read(at)?;
        items.extend(page.items);
        match page.next {
            Some(next) => at = Some(next),
            None => return Ok(items),
        }
    }
}
