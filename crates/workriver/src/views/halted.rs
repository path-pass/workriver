//! Work that stands still with nobody at it, three rows of "needs you" (page.md 7.2): a task its
//! agent stopped on without delivering, an intent whose team works and whose teamlead does
//! not run, and a manager that is not started again. None is stored: they are read from the
//! agents' rows, the reminders X14 sent and the teams, at each read.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use workriver_unit::Fault;

use super::intent::{Shown, shown};
use super::{Sqlite, View};
use crate::access::{Error, Role};
use crate::agents::{self, AgentState};
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId};
use crate::projects;
use crate::work::{self, Intent, Task};

/// How long an agent whose process ended, or cannot be seen, is left to come back by itself: a
/// teamlead is started again (X10), and a machine's service that starts finds its agents.
const GONE_FOR: Duration = Duration::from_secs(60);

/// A task held by an agent that does nothing for it: idle, reminded, and its teamlead told
/// (X14's second reminder), or its process `gone` for [`GONE_FOR`]. Since when.
pub struct Stopped {
    pub task: Task,
    pub name: String,
    pub project: ProjectId,
    pub agent: AgentId,
    pub agent_name: String,
    pub gone: bool,
    pub since: SystemTime,
}

/// An intent under way whose teamlead does not run, in the left column's word for why.
pub struct Leadless {
    pub intent: Intent,
    pub shown: Shown,
    /// How many times in a row it stopped soon after its start, when X10 starts it no more.
    pub tries: Option<u32>,
    pub since: SystemTime,
}

/// A project whose manager stopped soon after its start so many times in a row that X10 starts
/// it no more, and why the last time.
pub struct ManagerStopped {
    pub project: ProjectId,
    pub reason: work::Cause,
    pub tries: u32,
    pub since: SystemTime,
}

pub struct Halted {
    pub stopped: Vec<Stopped>,
    pub leadless: Vec<Leadless>,
    pub managers: Vec<ManagerStopped>,
    /// The intents under way whose open findings only the user is left to decide: those above, those
    /// whose teamlead is recorded as closed, whatever its team's state and wherever its machine is,
    /// and those whose team finished and whose teamlead ended, no row above: nothing is left to start.
    pub undecided: BTreeSet<IntentId>,
}

/// The machines that are here: what runs on one cut off is that machine's row.
fn here(b: &Sqlite, view: &View<'_>) -> Result<Vec<MachineId>, Fault> {
    Ok(projects::all_machines(b, view)?.into_iter().filter(|m| m.cut_off().is_none()).map(|m| m.id).collect())
}

/// The rows of the open projects (`open`) at `now`, the oldest first. `asking`: the agents a
/// request or a question of which waits for the user, who are not stopped but wait.
pub fn halted(b: &Sqlite, view: &View<'_>, open: &BTreeSet<ProjectId>, asking: &BTreeSet<AgentId>, now: SystemTime) -> Result<Halted, Error> {
    let machines = here(b, view)?;
    let intents: BTreeMap<IntentId, Intent> = work::delegated_in(b, view, open)?.into_iter().map(|i| (i.id.clone(), i)).collect();
    // From the work not done, never from the agents: those at rest are as many as the history.
    let held = work::held_in(b, view, &intents.keys().cloned().collect::<Vec<_>>())?;
    let holders: BTreeSet<AgentId> = held.iter().filter_map(|t| t.agent.clone()).collect();
    let agents: BTreeMap<AgentId, agents::Agent> = agents::halted_of(b, view, &holders.into_iter().collect::<Vec<_>>())?
        .into_iter()
        .filter(|a| a.machine.as_ref().is_some_and(|m| machines.contains(m)))
        // It waits for the user and has that row, also once it is gone: what it waits for stays.
        // One whose process ended waits for no quota.
        .filter(|a| a.unusable_reason.as_deref().is_none_or(|r| r == agents::QUOTA && a.state == AgentState::Stopped) && !asking.contains(&a.id))
        .filter(|a| match a.state {
            AgentState::Idle => true,
            // A teamlead that ended is its intent's row.
            _ => a.role() == Role::Worker && a.state_since + GONE_FOR <= now,
        })
        .map(|a| (a.id.clone(), a))
        .collect();
    let halted = held.into_iter().filter(|t| t.agent.as_ref().is_some_and(|a| agents.contains_key(a))).collect();
    let held: Vec<(Task, &agents::Agent)> = work::not_on_a_gate(b, view, halted)?
        .into_iter()
        .filter_map(|t| t.agent.as_ref().and_then(|a| agents.get(a)).map(|a| (t, a)))
        .collect();
    let idle: Vec<TaskId> = held.iter().filter(|(_, a)| a.state == AgentState::Idle).map(|(t, _)| t.id.clone()).collect();
    let mut told: BTreeSet<TaskId> = BTreeSet::new();
    for id in agents::escalated(b, view, &idle)? {
        // What the reminders ask too: a teamlead waits on any gate of its intent.
        if let Some((_, a)) = held.iter().find(|(t, _)| t.id == id) && !agents::waits_on_user(b, view, a)? {
            told.insert(id);
        }
    }
    let mut stopped: Vec<Stopped> = held
        .into_iter()
        .filter(|(t, a)| a.state != AgentState::Idle || told.contains(&t.id))
        .map(|(task, a)| {
            let i = &intents[&task.intent];
            Stopped { name: super::names::task_name(i.no, task.no), project: i.project.clone(), agent: a.id.clone(), agent_name: a.name.clone(), gone: a.state != AgentState::Idle, since: a.state_since, task }
        })
        .collect();
    stopped.sort_by_key(|s| s.since);

    let ids: Vec<IntentId> = intents.keys().cloned().collect();
    let teams: BTreeMap<IntentId, work::Team> = work::teams_of(b, view, &ids)?.into_iter().map(|t| (t.intent.clone(), t)).collect();
    let (mut leadless, mut undecided) = (Vec::new(), BTreeSet::new());
    for (a, closes) in agents::teamleads_of(b, view, &ids)? {
        let Some(intent) = a.intent().and_then(|i| intents.get(i)) else { continue };
        let is_here = intent.machine.as_ref().is_some_and(|m| machines.contains(m));
        let word = shown(intent, teams.get(&intent.id), Some((&a, &closes)), 0, None, agents::closed_by_removal(b, view, &a)?.is_some())?;
        // Recorded as closed it is gone, whatever its team's state and wherever its machine is; one
        // stopped or lost is while its machine can say so.
        let gone = match a.state {
            AgentState::Closed => true,
            AgentState::Stopped | AgentState::Lost => {
                let finished = teams.get(&intent.id).is_some_and(|t| t.state == work::TeamState::Finished);
                finished && is_here && a.state_since + GONE_FOR <= now
            }
            _ => false,
        };
        let due = is_here && match word {
            Shown::TeamleadClosed { .. } | Shown::MachineRemoved { .. } | Shown::StartFailed { .. } => true,
            Shown::Stuck { .. } => a.not_started_again().is_some() || a.state_since + GONE_FOR <= now,
            _ => false,
        };
        if due || gone {
            undecided.insert(intent.id.clone());
        }
        if due {
            leadless.push(Leadless { intent: intent.clone(), shown: word, tries: a.not_started_again(), since: a.state_since });
        }
    }
    leadless.sort_by_key(|l| l.since);

    let mut managers = Vec::new();
    for a in agents::managers_of(b, view, &open.iter().cloned().collect::<Vec<_>>())? {
        if !a.machine.as_ref().is_some_and(|m| machines.contains(m)) { continue }
        if let (Some(tries), Some(reason)) = (a.not_started_again(), a.start_error) {
            managers.push(ManagerStopped { project: a.project, reason: work::Cause::of(&reason), tries, since: a.state_since });
        }
    }
    managers.sort_by_key(|m| m.since);
    Ok(Halted { stopped, leadless, managers, undecided })
}

/// When each agent gone now has been so for [`GONE_FOR`]: the moments [`halted`] changes with
/// no write, for the change stream.
pub(super) fn fall_due(b: &Sqlite, view: &View<'_>) -> Result<Vec<SystemTime>, Fault> {
    Ok(agents::gone_on(b, view, &here(b, view)?)?.into_iter().map(|a| a.state_since + GONE_FOR).collect())
}
