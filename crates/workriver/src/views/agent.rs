//! An agent as the page reads it beyond its row (page.md 5.3, 14.1): what waits for it, in the
//! order its sidecar takes it in (R24 widened: the user's alone).

use workriver_chat::{Author, Chat, Message};
use crate::store::Sqlite;
use workriver_unit::{Fault, FaultKind};

use std::time::Instant;

use super::View;
use super::said::{self, TakeBack};
use crate::access::{self, Action, Caller, Error, Target, authorize};
use crate::agents::{self, Agent, AgentNotice, CloseOutcome};
use crate::agents::looks::Look;
use crate::delivery::{self, Kind, Sender, Timed};
use crate::ids::{AgentId, MessageId};
use crate::inputs;

/// Why this start's file was refused at hello, beside its state (machines.md 7.3).
#[derive(Clone, Copy, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum FileRefusal {
    Older,
}

/// One row of an agent's waiting list (page.md 5.3): the delivery not ended, who sent it, and
/// the message it refers to in the conversation (a message itself; an answer's request card),
/// with that message's first line. A stop and a close refer to no message: they name their
/// start (and a stop its turn). No place number (the user, 2026-12-09). "Take back" by the rule
/// of a message's state (`said::take_back`): the user's own message's.
pub struct WaitingRow {
    pub row: Timed,
    pub sender: String,
    pub message: Option<MessageId>,
    pub first_line: Option<String>,
    /// The message as workriver's notice of an agent, when it is one.
    pub notice: Option<AgentNotice>,
    pub take_back: Option<TakeBack>,
}

/// `agents/{id}/waiting`: R12's base (the agent), and R24 widened: every delivery of it that
/// has not ended, whoever sent it, in R4's order. Refused (R24) to anyone but the user.
pub fn waiting(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &AgentId) -> Result<Vec<WaitingRow>, Error> {
    let a = agents::show_agent(b, view, c, id)?;
    let p = c.principal(view)?;
    authorize(&p, Action::ReadReceipt, &Target::agent(agents::reference(&a)))?;
    let rows = delivery::waiting(b, view, id)?;
    let refers: Vec<Option<MessageId>> = rows.iter().map(|t| refers_to(b, view, t)).collect::<Result<_, Fault>>()?;
    let scope = access::chat::scope(&p)?;
    let asked: Vec<MessageId> = refers.iter().flatten().cloned().collect();
    let mut read: Vec<Message> = Vec::new();
    for batch in asked.chunks(workriver_chat::MOST_PER_PAGE as usize) {
        read.extend(chat.beginnings(view, &scope, batch).map_err(|e| Fault::new(FaultKind::Broken, format!("the messages agent {id} waits on cannot be read: {e}")))?);
    }
    rows.into_iter()
        .zip(refers)
        .map(|(row, message)| {
            let m = message.as_ref().map(|m| read.iter().find(|r| &r.id == m).ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, which agent {id} waits on, is not here")))).transpose()?;
            // A message's sender is its author; a `local` row's, its `by`.
            let sender = match row.row.kind {
                Kind::Message => m.map(|m| author(&m.author)),
                Kind::Answer | Kind::Stop | Kind::Close => row.row.by.as_ref().map(Sender::code),
            }
            .ok_or_else(|| Fault::new(FaultKind::Broken, format!("delivery {} names no sender", row.row.thing)))?;
            let first_line = m.map(|m| m.text.lines().next().unwrap_or("").to_string());
            let notice = m.and_then(|m| AgentNotice::of(m.record.as_ref()?.said.as_deref()?));
            let take_back = m.and_then(|m| said::take_back(&row.row, m.author == Author::Human, m.void_requested));
            Ok(WaitingRow { row, sender, message, first_line, notice, take_back })
        })
        .collect()
}

/// The message a delivery refers to in the conversation: a message's own id; an answer's
/// request card; none for a stop or a close.
fn refers_to(b: &Sqlite, view: &View<'_>, t: &Timed) -> Result<Option<MessageId>, Fault> {
    match t.row.kind {
        Kind::Message => MessageId::parse(t.row.thing.as_str()).map(Some).map_err(|_| Fault::new(FaultKind::Broken, format!("message delivery {} is no message id", t.row.thing))),
        Kind::Answer => inputs::card_of(b, view, &t.row.thing).map(Some),
        Kind::Stop | Kind::Close => Ok(None),
    }
}

/// A message's author as a delivery's sender is written (`human`, `workriver`, an agent's id).
fn author(a: &Author) -> String {
    match a {
        Author::Human => Sender::User.code(),
        Author::System => Sender::System.code(),
        Author::Agent(id) => Sender::Agent(id.clone()).code(),
    }
}

/// An agent's line by page.md 5.3's table: the first row that holds (its words and colour
/// are the page's). Row 12 and 12a are not rows of their own here: a harness that cannot be
/// used is the row's `unusable_reason` beside its state (the user: no logic of its own).
///
/// On the wire by name (`row`, wire.md 2 item 5), not by the table's number; each variant's
/// doc names its number.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(tag = "row", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Situation {
    /// 1: a close owed, and no binding for 45 s while its lock is held.
    CloseUnanswered,
    /// 2: a close owed, its sidecar gone and a process of that start running.
    CloseHarnessRuns,
    /// 3: a close owed, `starting` past its deadline, its sidecar not ended by its machine.
    CloseNotUp,
    /// 4: a close written that has not taken effect.
    Closing,
    /// 5: closed, its close's outcome listing this many processes still running (R19's).
    ClosedRunning { running: usize },
    /// 6: closed, by whom; nobody for a row never started (start number 0).
    Closed { by: Option<agents::By> },
    /// 6: closed by the removal of its machine.
    MachineRemoved,
    /// 7: `starting`.
    Starting,
    /// 8: `lost`, no binding for 45 s while its lock is held.
    Unanswered,
    /// 9: `lost`, its sidecar gone and its harness running.
    HarnessRuns,
    /// 10: `lost`.
    Lost,
    /// 11: `stopped`.
    Stopped,
    /// 13: `blocked`.
    Blocked,
    /// 14: `working`.
    Working,
    /// 15: `idle`.
    Idle,
}

impl Situation {
    /// The row of 5.3's table.
    pub fn row(&self) -> u8 {
        match self {
            Situation::CloseUnanswered => 1,
            Situation::CloseHarnessRuns => 2,
            Situation::CloseNotUp => 3,
            Situation::Closing => 4,
            Situation::ClosedRunning { .. } => 5,
            Situation::Closed { .. } | Situation::MachineRemoved => 6,
            Situation::Starting => 7,
            Situation::Unanswered => 8,
            Situation::HarnessRuns => 9,
            Situation::Lost => 10,
            Situation::Stopped => 11,
            Situation::Blocked => 13,
            Situation::Working => 14,
            Situation::Idle => 15,
        }
    }
}

/// 5.3's table over the row, its closes, what its last close found when the caller may read
/// it (R19; `None` otherwise) and what its machine last showed of its start, at `now`.
pub fn situation(a: &Agent, closes: &agents::Closes, outcome: Option<&CloseOutcome>, look: &Look, now: Instant) -> Situation {
    use agents::AgentState as S;
    if closes.owed() {
        return if look.silent(now) {
            Situation::CloseUnanswered
        } else if look.harness_runs() {
            Situation::CloseHarnessRuns
        } else if a.state == S::Starting && look.cannot_end {
            Situation::CloseNotUp
        } else {
            Situation::Closing
        };
    }
    match a.state {
        S::Closed if a.machine_removed() => Situation::MachineRemoved,
        S::Closed => match outcome.filter(|_| a.accounted()).map(running).filter(|n| *n > 0) {
            Some(n) => Situation::ClosedRunning { running: n },
            None => Situation::Closed { by: (a.generation > 0).then(|| closes.by()) },
        },
        S::Starting => Situation::Starting,
        S::Lost if look.silent(now) => Situation::Unanswered,
        S::Lost if look.harness_runs() => Situation::HarnessRuns,
        S::Lost => Situation::Lost,
        S::Stopped => Situation::Stopped,
        S::Blocked => Situation::Blocked,
        S::Working => Situation::Working,
        S::Idle => Situation::Idle,
    }
}

/// The processes an outcome lists as still running: those it could not end, and those it
/// could not check again (page.md 5.3).
pub fn running(o: &CloseOutcome) -> usize {
    o.alive.len() + o.unverifiable.len()
}

/// The previous run's leftovers (5.3, R19): what the sweep before this start left running, as
/// its outcome was recorded; nothing once this start's own close is accounted for.
pub fn leftovers(a: &Agent, outcome: Option<&CloseOutcome>) -> usize {
    outcome.filter(|_| !a.accounted()).map_or(0, running)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Situation as S, leftovers, situation};
    use crate::agents::looks::{Look, SILENCE};
    use crate::agents::{Agent, AgentState, By, CloseOutcome, Closes, Process, RoleScope, Unknown};
    use crate::ids::{AgentId, Fresh, IntentId, ProjectId};

    fn row(state: AgentState) -> Agent {
        Agent {
            id: AgentId::new(),
            machine: None,
            project: ProjectId::new(),
            scope: RoleScope::Worker(IntentId::new()),
            name: "w".into(),
            start: None,
            runs_model: None,
            runs_version: None,
            session: None,
            generation: 2,
            turn: 3,
            ended_turn: None,
            state,
            state_since: crate::ids::now(),
            unusable_reason: None,
            unusable_since: None,
            closed_generation: None,
            close_outcome: None,
            start_error: None,
            harness_error: None,
            launch_try: None,
            blind: None,
            up_since: None,
            short_runs: 0,
        }
    }

    fn closed(mut a: Agent) -> Agent {
        a.state = AgentState::Closed;
        a.closed_generation = Some(a.generation);
        a.close_outcome = Some("{}".into());
        a
    }

    fn outcome(alive: usize, unverifiable: usize) -> CloseOutcome {
        let p = || Process { pid: 7, start: "1".into(), marker: "m".into(), why: None };
        CloseOutcome { ended: vec![p()], alive: (0..alive).map(|_| p()).collect(), unverifiable: (0..unverifiable).map(|_| p()).collect(), incomplete: vec![] }
    }

    /// Each row of page.md 5.3's table where it holds, and the row before it where both do.
    #[test]
    fn an_agents_line_is_the_first_row_of_the_table_that_holds() {
        let now = Instant::now();
        let none = Closes { arrived: None, accounted: false };
        let owed = Closes { arrived: Some(By::Human), accounted: false };
        let seen = |u: Unknown, ago: Duration| Look { seen: Some((u, now - ago)), last: Some(now), ..Look::default() };
        let held = seen(Unknown::Held, SILENCE);
        let young = seen(Unknown::Held, SILENCE - Duration::from_secs(1));
        let runs = seen(Unknown::Runs, Duration::ZERO);
        let unsure = seen(Unknown::Unsure, SILENCE);
        let not_up = Look { cannot_end: true, ..Look::default() };
        let nothing = Look::default();
        let ran = outcome(1, 1);
        let none_left = outcome(0, 0);
        let starting_held = Look { cannot_end: true, ..held.clone() };
        let accounted = Closes { arrived: Some(By::Human), accounted: true };
        let cases: Vec<(&str, Agent, &Closes, Option<&CloseOutcome>, &Look, S)> = vec![
            ("1: owed, held for the bound", row(AgentState::Lost), &owed, None, &held, S::CloseUnanswered),
            ("1 over 3: while starting", row(AgentState::Starting), &owed, None, &starting_held, S::CloseUnanswered),
            ("2: owed, a process of the start runs", row(AgentState::Lost), &owed, None, &runs, S::CloseHarnessRuns),
            ("3: owed, starting, not ended at the deadline", row(AgentState::Starting), &owed, None, &not_up, S::CloseNotUp),
            ("4: owed, held not yet for the bound", row(AgentState::Lost), &owed, None, &young, S::Closing),
            ("4: owed, nothing that says which", row(AgentState::Idle), &owed, None, &unsure, S::Closing),
            ("4, not 3: not ended at the deadline, not starting", row(AgentState::Idle), &owed, None, &not_up, S::Closing),
            ("4 over 5: owed while the row says closed", closed(row(AgentState::Idle)), &owed, Some(&ran), &nothing, S::Closing),
            ("5: closed, its close left processes running", closed(row(AgentState::Idle)), &none, Some(&ran), &nothing, S::ClosedRunning { running: 2 }),
            ("6, not 5: what it found not the caller's", closed(row(AgentState::Idle)), &none, None, &nothing, S::Closed { by: Some(By::Workriver) }),
            ("6, not 5: nothing left running", closed(row(AgentState::Idle)), &accounted, Some(&none_left), &nothing, S::Closed { by: Some(By::Human) }),
            ("6: never started, closed by nobody", Agent { generation: 0, ..row(AgentState::Closed) }, &none, None, &nothing, S::Closed { by: None }),
            ("7: starting", row(AgentState::Starting), &none, None, &not_up, S::Starting),
            ("8: lost, held for the bound", row(AgentState::Lost), &none, None, &held, S::Unanswered),
            ("9: lost, a process of the start runs", row(AgentState::Lost), &none, None, &runs, S::HarnessRuns),
            ("10, not 8: held not yet for the bound", row(AgentState::Lost), &none, None, &young, S::Lost),
            ("10: lost, nothing that says which", row(AgentState::Lost), &none, None, &unsure, S::Lost),
            ("11: stopped", row(AgentState::Stopped), &none, None, &nothing, S::Stopped),
            ("13: blocked", row(AgentState::Blocked), &none, None, &nothing, S::Blocked),
            ("14: working", row(AgentState::Working), &none, None, &nothing, S::Working),
            ("15: idle", row(AgentState::Idle), &none, None, &nothing, S::Idle),
        ];
        for (what, a, closes, found, look, want) in cases {
            assert_eq!(situation(&a, closes, found, look, now), want, "{what}");
        }
        assert_eq!(
            [S::CloseUnanswered, S::CloseHarnessRuns, S::CloseNotUp, S::Closing, S::ClosedRunning { running: 1 }, S::Closed { by: None }, S::Starting, S::Unanswered, S::HarnessRuns, S::Lost, S::Stopped, S::Blocked, S::Working, S::Idle].map(|s| s.row()),
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15]
        );
    }

    /// The previous run's leftovers: what the sweep before this start left, until this start's
    /// own close is accounted for.
    #[test]
    fn the_previous_runs_leftovers_are_counted_from_the_sweep_before_the_start() {
        let mut a = row(AgentState::Idle);
        a.close_outcome = Some("{}".into());
        a.closed_generation = Some(1);
        assert_eq!(leftovers(&a, Some(&outcome(2, 1))), 3);
        assert_eq!(leftovers(&a, None), 0);
        assert_eq!(leftovers(&closed(row(AgentState::Idle)), Some(&outcome(2, 1))), 0, "its own close's outcome is row 5's");
    }
}
