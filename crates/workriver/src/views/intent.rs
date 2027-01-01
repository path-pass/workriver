//! An intent's state in the left column, in the order of README 5.2.

use super::{Sqlite, View};
use crate::access::{Action, Error, Principal, Target, authorize};
use crate::{agents, projects, work};
use crate::ids::MachineId;
use crate::agents::{Agent, AgentState, By, Closes};
use crate::work::{Intent, IntentState, Team, TeamState, Cause};
use std::time::SystemTime;
use workriver_unit::{Fault, FaultKind};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(tag = "word", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Shown {
    Abandoned,
    Done,
    Draft,
    /// Its machine is cut off, since when it was last heard.
    CutOff { #[ts(type = "number")] since_ms: u64 },
    CloseInProgress,
    StartFailed { reason: Cause },
    WaitingToStart,
    NeedsYou,
    TeamleadClosed { by: By },
    /// Its machine was removed: the teamlead had `started` and is closed, or its start failed.
    MachineRemoved { started: bool },
    Stuck { lead: AgentState, reason: Option<Cause> },
    WaitingForQuota { #[ts(type = "number")] since_ms: u64 },
    Finished,
    UnderWay,
}

/// `removed`: the removal of its machine is what closed the teamlead
/// ([`agents::closed_by_removal`]).
pub fn shown(intent: &Intent, team: Option<&Team>, lead: Option<(&Agent, &Closes)>, needs: u32, cut_off: Option<SystemTime>, removed: bool) -> Result<Shown, Fault> {
    use Shown::*;
    match intent.state {
        IntentState::Abandoned => return Ok(Abandoned),
        IntentState::Done => return Ok(Done),
        IntentState::Draft => return Ok(Draft),
        IntentState::Delegated => {}
    }
    let ms = |t: SystemTime| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    if let Some(since) = cut_off {
        return Ok(CutOff { since_ms: ms(since) });
    }
    let broken = |why: &str| Fault::new(FaultKind::Broken, format!("intent {}: {why}", intent.id));
    let (a, closes) = lead.ok_or_else(|| broken("no teamlead"))?;
    if closes.owed() {
        return Ok(CloseInProgress);
    }
    let Some(team) = team else { return Ok(WaitingToStart) };
    let reason = team.fail_reason.as_deref().map(Cause::of);
    match team.state {
        TeamState::Stopped => return Err(broken("a stopped team on a delegated intent")),
        TeamState::Failed if reason == Some(Cause::MachineRemoved) => return Ok(MachineRemoved { started: false }),
        TeamState::Failed => return Ok(StartFailed { reason: reason.ok_or_else(|| broken("no start failure reason"))? }),
        TeamState::Starting => return Ok(WaitingToStart),
        TeamState::Working | TeamState::Finished => {}
    }
    if needs > 0 {
        return Ok(NeedsYou);
    }
    if team.state == TeamState::Working {
        match a.state {
            AgentState::Closed if removed => return Ok(MachineRemoved { started: true }),
            AgentState::Closed => return Ok(TeamleadClosed { by: closes.by() }),
            lead @ (AgentState::Lost | AgentState::Stopped) => return Ok(Stuck { lead, reason }),
            _ => {}
        }
    }
    if a.unusable_reason.as_deref() == Some("quota") {
        let since = a.unusable_since.ok_or_else(|| broken("no time for quota"))?;
        return Ok(WaitingForQuota { since_ms: ms(since) });
    }
    Ok(if team.state == TeamState::Finished { Finished } else { UnderWay })
}

#[derive(Clone, Copy, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum IntentAct {
    Edit, Lead, Delegate, StartAgain, Reopen, Abandon, Supersede, Split, Done,
}

pub struct Line {
    pub intent: Intent,
    pub needs: u32,
    pub shown: Shown,
    pub acts: Vec<IntentAct>,
}

impl Line {
    /// One of the ended list. A done intent's team has finished and its teamlead is closed
    /// (W17), so it may be opened again, with another lead, while its project is open; an
    /// abandoned one never is.
    pub(super) fn ended(intent: Intent, open: bool) -> Result<Self, Fault> {
        let acts = if intent.state == IntentState::Done && open { vec![IntentAct::Lead, IntentAct::Reopen] } else { vec![] };
        Ok(Self { shown: shown(&intent, None, None, 0, None, false)?, intent, needs: 0, acts })
    }
}

// A state refusal removes the act. A failed read fails the view.
fn allowed(result: Result<(), Error>) -> Result<bool, Error> {
    match result {
        Ok(()) => Ok(true),
        Err(Error::Invalid(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether an ended role can be started again, and the name of the machine whose removal is
/// all that stands in the way.
pub(super) enum Again { No, Yes, Removed(String) }

impl Again {
    pub(super) fn on(b: &Sqlite, view: &View<'_>, machine: Option<&MachineId>) -> Result<Self, Fault> {
        Ok(match machine.map(|m| projects::removed_name(b, view, m)).transpose()?.flatten() {
            Some(name) => Again::Removed(name),
            None => Again::Yes,
        })
    }
}

pub(super) fn restart(b: &Sqlite, view: &View<'_>, p: &Principal<'_>, i: &Intent, team: Option<&Team>, a: &Agent, c: &Closes) -> Result<Again, Error> {
    let row = authorize(p, Action::IntentStartTeam, &Target::intent(&i.project, &i.id))?;
    if !allowed(work::delegated(row, i).and_then(|()| work::restart(row, &i.id, team, p.agent().is_some(), || Ok(agents::work_facts(a, c)))))? {
        return Ok(Again::No);
    }
    Ok(Again::on(b, view, i.machine.as_ref())?)
}

/// R1 has already authorized the user. W9, W14 and W15 share one test. `open`: its project is,
/// without which W13 reopens nothing, nor W10 sets the lead of a finished team.
pub(super) fn line(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, p: &Principal<'_>, open: bool, i: Intent, team: Option<&Team>, lead: Option<(&Agent, &Closes)>, needs: u32) -> Result<Line, Error> {
    use IntentAct::*;
    let cut_off = match &i.machine {
        Some(m) => projects::cut_off(b, view, m)?.map(|(_, since)| since),
        None => None,
    };
    let removed = match lead {
        Some((a, _)) => agents::closed_by_removal(b, view, a)?.is_some(),
        None => false,
    };
    let shown = shown(&i, team, lead, needs, cut_off, removed)?;
    let target = Target::intent(&i.project, &i.id);
    let mut acts = vec![];
    if allowed(work::open(authorize(p, Action::IntentEdit, &target)?, &i))? {
        acts.push(Edit);
        let draft = allowed(work::draft(authorize(p, Action::IntentDelegate, &target)?, &i))?;
        let again = match lead {
            Some((a, c)) => matches!(restart(b, view, p, &i, team, a, c)?, Again::Yes),
            None => false,
        };
        let reopen = open && allowed(work::finished(authorize(p, Action::IntentStartTeam, &target)?, &i.id, team).map(|_| ()))?;
        let facts = || lead.map(|(a, c)| agents::work_facts(a, c)).ok_or_else(|| Fault::new(FaultKind::Broken, format!("intent {}: no teamlead", i.id)));
        if (draft || again || reopen) && allowed(work::lead_open(authorize(p, Action::IntentLeadModel, &target)?, &i, team, p.agent().is_some(), facts))? {
            acts.push(Lead);
        }
        acts.extend(draft.then_some(Delegate).into_iter().chain(again.then_some(StartAgain)).chain(reopen.then_some(Reopen)));
        acts.extend([Abandon, Supersede]);
        let split = Target::project(&i.project).and(Target::intent(&i.project, &i.id));
        if allowed(work::delegated(authorize(p, Action::IntentSplit, &split)?, &i))? {
            acts.push(Split);
            if allowed(work::finishable(authorize(p, Action::IntentDone, &target)?, &i.id, team, others, view))? {
                acts.push(Done);
            }
        }
    }
    Ok(Line { intent: i, needs, shown, acts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::RoleScope;
    use crate::ids::{AgentId, Fresh, IntentId, ProjectId, TeamId};
    use crate::projects::Model;
    use std::time::{Duration, UNIX_EPOCH};

    fn working() -> (Intent, Team, Agent, Closes) {
        let machine = MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap();
        let i = Intent {
            id: IntentId::new(), project: ProjectId::new(), no: 1, title: "one".into(), goal: "go".into(),
            state: IntentState::Delegated, rank: 1, size: None, machine: Some(machine.clone()), brief: None,
            lead: Model { harness: "test".into(), model: None }, supersedes: None, split_from: None,
            start_try: 0, start_by: None, close_note: None, findings: Default::default(),
        };
        let t = Team { id: TeamId::new(), intent: i.id.clone(), machine: machine.clone(), state: TeamState::Working, tried: 0, fail_reason: None, handoff: None };
        let a = Agent {
            id: AgentId::new(), machine: Some(machine), project: i.project.clone(), scope: RoleScope::Teamlead(i.id.clone()),
            name: "teamlead".into(), start: None, runs_model: None, runs_version: None, session: None, generation: 1,
            turn: 1, ended_turn: None, state: AgentState::Idle, state_since: UNIX_EPOCH, unusable_reason: None,
            unusable_since: None, closed_generation: None, close_outcome: None, start_error: None,
            harness_error: None, launch_try: None, blind: None, up_since: None, short_runs: 0,
        };
        (i, t, a, Closes::default())
    }

    #[test]
    fn abandoned() {
        let (mut i, ..) = working();
        i.state = IntentState::Abandoned;
        assert_eq!(shown(&i, None, None, 1, None, false).unwrap(), Shown::Abandoned);
    }

    #[test]
    fn done() {
        let (mut i, ..) = working();
        i.state = IntentState::Done;
        assert_eq!(shown(&i, None, None, 1, None, false).unwrap(), Shown::Done);
    }

    #[test]
    fn draft() {
        let (mut i, ..) = working();
        i.state = IntentState::Draft;
        assert_eq!(shown(&i, None, None, 0, None, false).unwrap(), Shown::Draft);
    }

    #[test]
    fn cut_off_before_all_but_the_intents_own_end() {
        let (mut i, mut t, a, mut c) = working();
        c.arrived = Some(By::Human);
        t.state = TeamState::Failed;
        let since = Some(UNIX_EPOCH + Duration::from_millis(7));
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, since, false).unwrap(), Shown::CutOff { since_ms: 7 });
        assert_eq!(shown(&i, None, Some((&a, &c)), 0, since, false).unwrap(), Shown::CutOff { since_ms: 7 });
        i.state = IntentState::Done;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, since, false).unwrap(), Shown::Done);
    }

    #[test]
    fn close_owed_even_if_closed() {
        let (i, mut t, mut a, mut c) = working();
        a.state = AgentState::Closed;
        c.arrived = Some(By::Human);
        t.state = TeamState::Failed;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, None, false).unwrap(), Shown::CloseInProgress);
    }

    #[test]
    fn failed_before_needs() {
        let (i, mut t, a, c) = working();
        t.state = TeamState::Failed;
        t.fail_reason = Some("bad start".into());
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, None, false).unwrap(), Shown::StartFailed { reason: Cause::Text { text: "bad start".into() } });
    }

    #[test]
    fn waiting_before_and_during_start() {
        let (i, mut t, a, c) = working();
        t.state = TeamState::Starting;
        assert_eq!(shown(&i, None, Some((&a, &c)), 1, None, false).unwrap(), Shown::WaitingToStart);
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, None, false).unwrap(), Shown::WaitingToStart);
    }

    #[test]
    fn needs_before_closed() {
        let (i, t, mut a, c) = working();
        a.state = AgentState::Closed;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 1, None, false).unwrap(), Shown::NeedsYou);
    }

    #[test]
    fn closed_names_who() {
        let (i, t, mut a, mut c) = working();
        a.state = AgentState::Closed;
        c.arrived = Some(By::Human);
        c.accounted = true;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::TeamleadClosed { by: By::Human });
    }

    #[test]
    fn stuck_after_failure() {
        let (i, mut t, mut a, c) = working();
        a.state = AgentState::Stopped;
        t.fail_reason = Some("retry".into());
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::Stuck { lead: AgentState::Stopped, reason: Some(Cause::Text { text: "retry".into() }) });
    }

    #[test]
    fn lost_is_stuck() {
        let (i, t, mut a, c) = working();
        a.state = AgentState::Lost;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::Stuck { lead: AgentState::Lost, reason: None });
    }

    #[test]
    fn quota_before_finished() {
        let (i, mut t, mut a, c) = working();
        t.state = TeamState::Finished;
        a.unusable_reason = Some("quota".into());
        a.unusable_since = Some(UNIX_EPOCH + Duration::from_millis(1234));
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::WaitingForQuota { since_ms: 1234 });
    }

    #[test]
    fn finished_even_after_close() {
        let (i, mut t, mut a, c) = working();
        t.state = TeamState::Finished;
        a.state = AgentState::Closed;
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::Finished);
    }

    #[test]
    fn working_without_quota() {
        let (i, t, mut a, c) = working();
        a.unusable_reason = Some("sign_in".into());
        assert_eq!(shown(&i, Some(&t), Some((&a, &c)), 0, None, false).unwrap(), Shown::UnderWay);
    }
}
