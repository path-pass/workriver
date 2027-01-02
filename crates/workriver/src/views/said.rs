//! What a delivery says on the page (page.md section 9): one function from a delivery's row,
//! its place in its agent's line and its agent's row to the words of section 9 and what
//! stands beside them, as codes; the dictionaries hold the text (page.md 21.2, `views`). A
//! receipt's rows (a gate answer, a sweep: inputs.md 1.2) have their words here too.

use std::time::SystemTime;

use workriver_unit::{Fault, FaultKind};

use crate::agents::{Agent, AgentState};
use crate::delivery::{Delivery, Kind, State, Timed, reason};
use crate::ids::AgentId;
use crate::inputs::{GateAnswer, Sweep};

/// Section 9's words, one per state of a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Word {
    /// `waiting`.
    NotDelivered,
    /// `not_done` with a reason other than `refused` and `no_output`: it is over.
    NotDeliveredEnded,
    /// `begun`.
    InProgress,
    /// `effect`; its text is the kind's (a message "took effect", a stop "stop sent").
    TookEffect,
    /// `not_done` with `refused` or `no_output`.
    DidNotTakeEffect,
    /// `unknown`.
    CannotBeConfirmed,
    /// `taken_back`.
    TakenBack,
}

impl Word {
    pub fn code(self) -> &'static str {
        match self {
            Word::NotDelivered => "not_delivered",
            Word::NotDeliveredEnded => "not_delivered_ended",
            Word::InProgress => "in_progress",
            Word::TookEffect => "took_effect",
            Word::DidNotTakeEffect => "did_not_take_effect",
            Word::CannotBeConfirmed => "cannot_be_confirmed",
            Word::TakenBack => "taken_back",
        }
    }
}

/// What stands beside the words: the first that holds (section 9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    /// The agent's state as its line has it (5.3); `started` false for a role never started
    /// (start number 0), which has no state word.
    Agent { state: AgentState, started: bool },
    /// Its harness cannot be used now: why and since when (5.3 rows 12, 12a).
    Unusable { reason: String, since: SystemTime },
    /// A waiting message's place among its agent's waiting messages, from 1.
    Place(u32),
    /// The machine of its agent was removed, by its name: nothing more is heard of it.
    MachineRemoved(String),
    /// The machine of its agent is cut off, by its name: what waits goes when it is back.
    MachineCutOff(String),
}

/// What is wrong with an agent's machine, with the machine's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Away {
    /// Its removal closed the agent (`agents::closed_by_removal`).
    Removed(String),
    CutOff(String),
}

/// "Take back" on the user's own message (7.1; decision 111, 173).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum TakeBack {
    /// It waits: the user can take it back.
    Offered,
    /// Asked, and the row has not ended yet.
    Asked,
    /// Asked, and the row was begun or ended before it arrived: "came too late".
    TooLate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub kind: Kind,
    /// The agent the row is delivered to (a message to a role names one): whose state stands
    /// beside it, and whose output the page links to when it cannot be confirmed.
    pub agent: AgentId,
    pub word: Word,
    pub reason: Option<String>,
    pub beside: Option<Beside>,
    /// Since when it waits (`waiting`) or is in progress (`begun`): the row's time, shown as
    /// how long (page.md 14.3: counted on the page). When it cannot be confirmed (`unknown`),
    /// since when its agent's output is to be looked at: when it was begun, if it was.
    pub since: Option<String>,
    pub take_back: Option<TakeBack>,
}

/// What a delivery says (section 9), from its row, its place in its agent's line (a waiting
/// message's, `Line::place`) and its agent's row, read in one view; `own` when the message is
/// the reader's (the user's) own, the one that may be taken back, and `void` when its
/// take-back was asked. A waiting message with no place is a fault: the row and the line
/// were read in one view. `away` is what is wrong with the agent's machine, if anything.
pub fn said(t: &Timed, place: Option<u32>, agent: &Agent, away: Option<Away>, own: bool, void: bool) -> Result<Said, Fault> {
    let d = &t.row;
    // The agent's state when it is not running (5.3): a role never started has none.
    let state = || Beside::Agent { state: agent.state, started: agent.generation > 0 };
    let (removed, cut_off) = match away {
        Some(Away::Removed(m)) => (Some(Beside::MachineRemoved(m)), None),
        Some(Away::CutOff(m)) => (None, Some(Beside::MachineCutOff(m))),
        None => (None, None),
    };
    // What keeps the agent from running whatever its machine does; then the cut, the cause
    // when its sidecar does not answer or its start does not go on; then any other state.
    let ended = agent.generation == 0 || matches!(agent.state, AgentState::Stopped | AgentState::Closed);
    let not_running = removed.clone().or_else(|| ended.then(state)).or(cut_off).or_else(|| (!agent.state.running()).then(state));
    let unusable = agent.unusable_reason.clone().zip(agent.unusable_since).map(|(reason, since)| Beside::Unusable { reason, since });
    let take_back = take_back(d, own, void);
    let (word, beside, since) = match d.state {
        State::Waiting => {
            let place = match d.kind {
                Kind::Message => Some(Beside::Place(place.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the waiting message {} is not in its agent's line", d.thing)))?)),
                // A place is a message's alone (page.md 5.3, decided by the user 2026-12-09).
                Kind::Stop | Kind::Answer | Kind::Close => None,
            };
            (word(d), not_running.or(unusable).or(place), Some(t.created_at.clone()))
        }
        // The state last stated, with the harness that cannot be used beside it in both states
        // (page.md section 9, decided by the user 2026-12-09).
        State::Begun => (word(d), not_running.or(unusable), t.begun_at.clone()),
        State::Effect | State::NotDone => (word(d), None, None),
        State::Unknown => (word(d), Some(removed.unwrap_or_else(state)), t.begun_at.clone()),
        State::TakenBack => (word(d), None, None),
    };
    Ok(Said { kind: d.kind, agent: d.agent.clone(), word, reason: d.reason.clone(), beside, since, take_back })
}

/// "Take back" on a delivery (7.1), for the reader: offered on its own message (`own`) alone,
/// while it waits; "asked" once asked (`void`), which a schedule's run is too, by its schedule;
/// asked, and begun or ended before the take-back arrived: "came too late". None once taken
/// back, and for anything else.
pub fn take_back(d: &Delivery, own: bool, void: bool) -> Option<TakeBack> {
    if !(own || void) || d.kind != Kind::Message {
        return None;
    }
    match d.state {
        State::Waiting => Some(if void { TakeBack::Asked } else { TakeBack::Offered }),
        State::TakenBack => None,
        State::Begun | State::Effect | State::NotDone | State::Unknown => void.then_some(TakeBack::TooLate),
    }
}

/// A delivery's words (section 9), from its state and its reason alone: what [`said`] says,
/// and what an agent's line says of the user's stop and close (5.3).
pub fn word(d: &Delivery) -> Word {
    match d.state {
        State::Waiting => Word::NotDelivered,
        State::Begun => Word::InProgress,
        State::Effect => Word::TookEffect,
        State::NotDone => match d.reason.as_deref() {
            Some(reason::REFUSED | reason::NO_OUTPUT) => Word::DidNotTakeEffect,
            _ => Word::NotDeliveredEnded,
        },
        State::Unknown => Word::CannotBeConfirmed,
        State::TakenBack => Word::TakenBack,
    }
}

/// A gate answer's words (section 9): `confirmed`, it took effect ("answered: done"); else
/// `not_accepted`, it did not, with its receipt's reason.
pub fn gate_answer(a: &GateAnswer) -> Word {
    match a.receipt {
        Ok(_) => Word::TookEffect,
        Err(_) => Word::DidNotTakeEffect,
    }
}

/// A sweep's words (section 9): `accepted`, in progress, until the machine's report confirms
/// it; then it took effect, per process as the report says. A machine that was `removed`
/// reports no more.
pub fn sweep(s: &Sweep, removed: bool) -> Word {
    match s.report {
        None if removed => Word::CannotBeConfirmed,
        None => Word::InProgress,
        Some(_) => Word::TookEffect,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::agents::{By, RoleScope, Start};
    use crate::delivery::{Delivery, Origin, Sender};
    use crate::ids::{Fresh, IntentId, ProjectId, ThingId};

    fn agent(state: AgentState, generation: u32) -> Agent {
        Agent {
            id: AgentId::new(),
            machine: None,
            project: ProjectId::new(),
            scope: RoleScope::Worker(IntentId::new()),
            name: "w".into(),
            start: (generation > 0).then(|| Start { harness: "codex".into(), model: None, dir: "/w".into(), started_by: By::Human }),
            runs_model: None,
            runs_version: None,
            session: None,
            generation,
            turn: 0,
            state,
            state_since: UNIX_EPOCH,
            unusable_reason: None,
            unusable_since: None,
            closed_generation: None,
            close_outcome: None,
            start_error: None,
            harness_error: None,
            launch_try: None,
            blind: None,
            ended_turn: None,
            up_since: None,
            short_runs: 0,
        }
    }

    fn row(a: &Agent, kind: Kind, order_no: u32, no: i64, state: State, reason: Option<&str>) -> Timed {
        let row = Delivery { kind, thing: ThingId::new(), origin: Origin::Row, by: Some(Sender::User), agent: a.id.clone(), generation: None, turn: None, request: None, order_no, no, state, reason: reason.map(str::to_string) };
        Timed { row, created_at: format!("c{no}"), begun_at: (state == State::Begun).then(|| format!("b{no}")) }
    }

    #[test]
    fn a_waiting_message_shows_the_first_of_the_agents_state_its_harness_and_its_place() {
        let mut a = agent(AgentState::Idle, 1);
        let first = row(&a, Kind::Message, 1000, 1, State::Waiting, None);
        let second = row(&a, Kind::Message, 1000, 2, State::Waiting, None);
        let s = said(&second, Some(2), &a, None, true, false).unwrap();
        assert_eq!((s.word, s.beside, s.since.as_deref(), s.take_back), (Word::NotDelivered, Some(Beside::Place(2)), Some("c2"), Some(TakeBack::Offered)));
        assert_eq!(said(&second, Some(2), &a, None, true, true).unwrap().take_back, Some(TakeBack::Asked));
        assert_eq!(said(&second, Some(2), &a, None, false, false).unwrap().take_back, None, "not the reader's own");
        let since = UNIX_EPOCH + Duration::from_secs(7);
        (a.unusable_reason, a.unusable_since) = (Some("sign_in".into()), Some(since));
        assert_eq!(said(&first, Some(1), &a, None, true, false).unwrap().beside, Some(Beside::Unusable { reason: "sign_in".into(), since }));
        a.state = AgentState::Stopped;
        assert_eq!(said(&first, Some(1), &a, None, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Stopped, started: true }));
        let never = agent(AgentState::Stopped, 0);
        let r = row(&never, Kind::Message, 1000, 3, State::Waiting, None);
        assert_eq!(said(&r, Some(1), &never, None, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Stopped, started: false }));
    }

    #[test]
    fn a_begun_message_shows_how_long_and_what_stops_its_agent_but_never_a_place() {
        let mut a = agent(AgentState::Working, 1);
        let held = row(&a, Kind::Message, 1000, 1, State::Begun, None);
        let next = row(&a, Kind::Message, 1000, 2, State::Waiting, None);
        let s = said(&held, None, &a, None, true, false).unwrap();
        assert_eq!((s.word, s.beside.clone(), s.since.as_deref(), s.take_back), (Word::InProgress, None, Some("b1"), None));
        assert_eq!(said(&next, Some(1), &a, None, true, false).unwrap().beside, Some(Beside::Place(1)), "behind the one held");
        // Its harness cannot be used: said beside the state last stated (page.md section 9).
        let since = UNIX_EPOCH + Duration::from_secs(60);
        (a.unusable_reason, a.unusable_since) = (Some("quota".into()), Some(since));
        assert_eq!(said(&held, None, &a, None, true, false).unwrap(), Said { beside: Some(Beside::Unusable { reason: "quota".into(), since }), ..s.clone() });
        a.state = AgentState::Lost;
        assert_eq!(said(&held, None, &a, None, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Lost, started: true }), "its state first");
    }

    #[test]
    fn a_cut_off_machine_comes_after_an_ended_agent_and_before_all_else() {
        let cut = || Some(Away::CutOff("b".into()));
        let beside = |a: &Agent, state| {
            let place = (state == State::Waiting).then_some(1);
            said(&row(a, Kind::Message, 1000, 1, state, None), place, a, cut(), true, false).unwrap().beside
        };
        for state in [State::Waiting, State::Begun] {
            for (s, generation) in [(AgentState::Stopped, 1), (AgentState::Closed, 1), (AgentState::Closed, 0)] {
                assert_eq!(beside(&agent(s, generation), state), Some(Beside::Agent { state: s, started: generation > 0 }), "{s:?}");
            }
            for s in [AgentState::Lost, AgentState::Starting, AgentState::Idle, AgentState::Working, AgentState::Blocked] {
                let mut a = agent(s, 1);
                (a.unusable_reason, a.unusable_since) = (Some("quota".into()), Some(UNIX_EPOCH));
                assert_eq!(beside(&a, state), Some(Beside::MachineCutOff("b".into())), "{s:?}");
            }
        }
        let a = agent(AgentState::Lost, 1);
        assert_eq!(beside(&a, State::Unknown), Some(Beside::Agent { state: AgentState::Lost, started: true }), "its state, where to look");
        assert_eq!(beside(&a, State::Effect), None);
    }

    #[test]
    fn a_waiting_stop_answer_or_close_has_no_place() {
        let a = agent(AgentState::Working, 1);
        for kind in [Kind::Stop, Kind::Answer, Kind::Close] {
            let r = row(&a, kind, 200, 1, State::Waiting, None);
            let s = said(&r, None, &a, None, false, false).unwrap();
            assert_eq!((s.kind, s.word, s.beside, s.take_back), (kind, Word::NotDelivered, None, None), "{kind:?}");
        }
    }

    #[test]
    fn each_end_has_its_word_and_a_take_back_asked_too_late_says_so() {
        let a = agent(AgentState::Idle, 1);
        let cases = [
            (State::Effect, None, Word::TookEffect),
            (State::NotDone, Some(reason::REFUSED), Word::DidNotTakeEffect),
            (State::NotDone, Some(reason::NO_OUTPUT), Word::DidNotTakeEffect),
            (State::NotDone, Some(reason::TURN_ENDED), Word::NotDeliveredEnded),
            (State::NotDone, Some(reason::NOT_VISIBLE), Word::NotDeliveredEnded),
            (State::Unknown, None, Word::CannotBeConfirmed),
            (State::TakenBack, None, Word::TakenBack),
        ];
        for (state, why, word) in cases {
            let r = row(&a, Kind::Message, 1000, 1, state, why);
            let s = said(&r, None, &a, None, true, true).unwrap();
            assert_eq!((s.word, s.reason.as_deref(), s.since), (word, why, None), "{state:?}");
            let late = if state == State::TakenBack { None } else { Some(TakeBack::TooLate) };
            assert_eq!(s.take_back, late, "{state:?}");
            assert_eq!(said(&r, None, &a, None, true, false).unwrap().take_back, None, "{state:?}: nothing asked, nothing offered");
        }
        // Cannot be confirmed: the agent's present state beside it, and where to look, its
        // output since the row was begun.
        let mut r = row(&a, Kind::Message, 1000, 1, State::Unknown, None);
        r.begun_at = Some("b1".into());
        let unknown = said(&r, None, &a, None, false, false).unwrap();
        assert_eq!((unknown.beside, unknown.agent, unknown.since.as_deref()), (Some(Beside::Agent { state: AgentState::Idle, started: true }), a.id.clone(), Some("b1")));
    }

    #[test]
    fn a_receipt_has_the_words_of_its_progress() {
        use crate::agents::CloseOutcome;
        use crate::ids::{InputId, MachineId, MessageId, TaskId};
        use crate::work::{GateRefusal, Verdict};
        let answer = |receipt| GateAnswer { id: InputId::new(), task: TaskId::new(), verdict: Verdict::Done(None), receipt, at: String::new() };
        assert_eq!(gate_answer(&answer(Ok(MessageId::parse("0193a000-0000-7000-8000-0000000000ab").unwrap()))), Word::TookEffect, "confirmed");
        for r in [GateRefusal::NoTarget, GateRefusal::IntentAbandoned, GateRefusal::AlreadyAnswered, GateRefusal::NotWaiting] {
            assert_eq!(gate_answer(&answer(Err(r))), Word::DidNotTakeEffect, "not_accepted: {r:?}");
        }
        let mut s = Sweep { id: InputId::new(), machine: MachineId::parse("0193a000-0000-7000-8000-0000000000aa").unwrap(), processes: Vec::new(), report: None };
        assert_eq!(sweep(&s, false), Word::InProgress, "accepted");
        s.report = Some(CloseOutcome::default());
        assert_eq!(sweep(&s, false), Word::TookEffect, "confirmed");
    }

    #[test]
    fn a_waiting_message_with_no_place_is_a_fault() {
        let a = agent(AgentState::Idle, 1);
        let r = row(&a, Kind::Message, 1000, 1, State::Waiting, None);
        assert!(said(&r, None, &a, None, false, false).is_err());
    }
}
