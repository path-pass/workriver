//! The findings put off in a project (task-panel.md 2.11): deferred, or picked by the user to be
//! done and not done yet, each with the name of the review it came from and its intent.

use std::collections::BTreeMap;

use super::{Sqlite, View};
use crate::access::{Action, Caller, Error, Target, authorize};
use crate::ids::{IntentId, ProjectId, TaskId};
use crate::projects;
use crate::work::{self, Finding, FindingState, Intent, Task, Team};

pub struct PutOff {
    pub finding: Finding,
    pub name: String,
    /// Of its intent, which many share, what the row says.
    pub intent: IntentId,
    pub no: i64,
    pub title: String,
    /// Whether the intent can be given work now.
    pub takes: bool,
}

/// R21: the to-dos' last group; the user, the project's manager. The highest first, then the
/// one put off the longest ago.
pub fn put_off(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId) -> Result<Vec<PutOff>, Error> {
    projects::project(b, view, project)?.ok_or_else(|| super::diff::not_found("project", project))?;
    authorize(&c.principal(view)?, Action::ReadTodos, &Target::project(project))?;
    let intents: BTreeMap<IntentId, Intent> = work::all_intents(b, view, project)?.into_iter().map(|i| (i.id.clone(), i)).collect();
    let ids: Vec<IntentId> = intents.keys().cloned().collect();
    let mut found = work::findings_in(b, view, &ids, &[FindingState::Deferred, FindingState::Scheduled])?;
    found.sort_by_key(|f| (f.level as u8, f.decided_at.clone(), f.id.clone()));
    let reviews: Vec<TaskId> = found.iter().map(|f| f.task.clone()).collect();
    let tasks: BTreeMap<TaskId, Task> = work::tasks_in(b, view, &reviews)?.into_iter().map(|t| (t.id.clone(), t)).collect();
    let teams: BTreeMap<IntentId, Team> = work::teams_of(b, view, &ids)?.into_iter().map(|t| (t.intent.clone(), t)).collect();
    Ok(found
        .into_iter()
        .map(|finding| {
            let task = &tasks[&finding.task];
            let i = &intents[&task.intent];
            PutOff { name: super::names::task_name(i.no, task.no), takes: work::takes_work(i, teams.get(&i.id)), intent: i.id.clone(), no: i.no, title: i.title.clone(), finding }
        })
        .collect())
}
