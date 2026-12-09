//! What a delivery says on the page (page.md section 9): one function from a delivery's row,
//! its agent's line and its agent's row to the words of section 9 and what stands beside
//! them, as codes; the dictionaries hold the text (page.md 21.2, `views`).

use std::time::SystemTime;

use workriver_unit::{Fault, FaultKind};

use crate::agents::{Agent, AgentState};
use crate::delivery::{Kind, Line, State, Timed, reason};

/// Section 9's words, one per state of a delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

/// "Take back" on the user's own message (7.1; decision 111, 173).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    pub word: Word,
    pub reason: Option<String>,
    pub beside: Option<Beside>,
    /// Since when it waits (`waiting`) or is in progress (`begun`): the row's time, shown as
    /// how long (page.md 14.3: counted on the page).
    pub since: Option<String>,
    pub take_back: Option<TakeBack>,
}

/// What a delivery says (section 9), from its row, its agent's line and its agent's row, read
/// in one view; `own` when the message is the reader's (the user's) own, the one that may be
/// taken back, and `void` when its take-back was asked. A waiting message the line does not
/// place is a fault: the row and the line were read in one view.
pub fn said(t: &Timed, line: &Line, agent: &Agent, own: bool, void: bool) -> Result<Said, Fault> {
    let d = &t.row;
    if d.agent != agent.id {
        return Err(Fault::new(FaultKind::Broken, format!("the delivery {} of agent {} was read with agent {}", d.thing, d.agent, agent.id)));
    }
    // The agent's state when it is not running (5.3): a role never started has none.
    let not_running = (!agent.state.running()).then_some(Beside::Agent { state: agent.state, started: agent.generation > 0 });
    let unusable = agent.unusable_reason.clone().zip(agent.unusable_since).map(|(reason, since)| Beside::Unusable { reason, since });
    let (word, beside, since) = match d.state {
        State::Waiting => {
            let place = match d.kind {
                Kind::Message => Some(Beside::Place(line.place(&d.thing).ok_or_else(|| Fault::new(FaultKind::Broken, format!("the waiting message {} is not in its agent's line", d.thing)))?)),
                // A place is a message's alone (page.md 5.3, decided by the user 2026-12-09).
                Kind::Stop | Kind::Answer | Kind::Close => None,
            };
            (Word::NotDelivered, not_running.or(unusable).or(place), Some(t.created_at.clone()))
        }
        // The state last stated, with the harness that cannot be used beside it in both states
        // (page.md section 9, decided by the user 2026-12-09).
        State::Begun => (Word::InProgress, not_running.or(unusable), t.begun_at.clone()),
        State::Effect => (Word::TookEffect, None, None),
        State::NotDone => match d.reason.as_deref() {
            Some(reason::REFUSED | reason::NO_OUTPUT) => (Word::DidNotTakeEffect, None, None),
            _ => (Word::NotDeliveredEnded, None, None),
        },
        State::Unknown => (Word::CannotBeConfirmed, Some(Beside::Agent { state: agent.state, started: agent.generation > 0 }), None),
        State::TakenBack => (Word::TakenBack, None, None),
    };
    let take_back = match (own && d.kind == Kind::Message, d.state, void) {
        (false, _, _) => None,
        (true, State::Waiting, false) => Some(TakeBack::Offered),
        (true, State::Waiting, true) => Some(TakeBack::Asked),
        (true, State::TakenBack, _) | (true, _, false) => None,
        (true, _, true) => Some(TakeBack::TooLate),
    };
    Ok(Said { kind: d.kind, word, reason: d.reason.clone(), beside, since, take_back })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::agents::{By, RoleScope, Start};
    use crate::delivery::{Delivery, Origin, Sender};
    use crate::ids::{AgentId, Fresh, IntentId, ProjectId, ThingId};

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
            launch_try: None,
            blind: None,
            ended_turn: None,
        }
    }

    fn row(a: &Agent, kind: Kind, order_no: u32, no: i64, state: State, reason: Option<&str>) -> Timed {
        let row = Delivery { kind, thing: ThingId::new(), origin: Origin::Row, by: Some(Sender::User), agent: a.id.clone(), generation: None, turn: None, request: None, order_no, no, state, reason: reason.map(str::to_string) };
        Timed { row, created_at: format!("c{no}"), begun_at: (state == State::Begun).then(|| format!("b{no}")) }
    }

    fn open(rows: &[&Timed]) -> Line {
        Line::new(rows.iter().filter(|t| matches!(t.row.state, State::Waiting | State::Begun)).map(|t| (*t).clone()).collect())
    }

    #[test]
    fn a_waiting_message_shows_the_first_of_the_agents_state_its_harness_and_its_place() {
        let mut a = agent(AgentState::Idle, 1);
        let first = row(&a, Kind::Message, 1000, 1, State::Waiting, None);
        let second = row(&a, Kind::Message, 1000, 2, State::Waiting, None);
        let line = open(&[&first, &second]);
        let s = said(&second, &line, &a, true, false).unwrap();
        assert_eq!((s.word, s.beside, s.since.as_deref(), s.take_back), (Word::NotDelivered, Some(Beside::Place(2)), Some("c2"), Some(TakeBack::Offered)));
        assert_eq!(said(&second, &line, &a, true, true).unwrap().take_back, Some(TakeBack::Asked));
        assert_eq!(said(&second, &line, &a, false, false).unwrap().take_back, None, "not the reader's own");
        let since = UNIX_EPOCH + Duration::from_secs(7);
        (a.unusable_reason, a.unusable_since) = (Some("sign_in".into()), Some(since));
        assert_eq!(said(&first, &line, &a, true, false).unwrap().beside, Some(Beside::Unusable { reason: "sign_in".into(), since }));
        a.state = AgentState::Stopped;
        assert_eq!(said(&first, &line, &a, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Stopped, started: true }));
        let never = agent(AgentState::Stopped, 0);
        let r = row(&never, Kind::Message, 1000, 3, State::Waiting, None);
        assert_eq!(said(&r, &open(&[&r]), &never, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Stopped, started: false }));
    }

    #[test]
    fn a_begun_message_shows_how_long_and_what_stops_its_agent_but_never_a_place() {
        let mut a = agent(AgentState::Working, 1);
        let held = row(&a, Kind::Message, 1000, 1, State::Begun, None);
        let next = row(&a, Kind::Message, 1000, 2, State::Waiting, None);
        let line = open(&[&held, &next]);
        let s = said(&held, &line, &a, true, false).unwrap();
        assert_eq!((s.word, s.beside.clone(), s.since.as_deref(), s.take_back), (Word::InProgress, None, Some("b1"), None));
        assert_eq!(said(&next, &line, &a, true, false).unwrap().beside, Some(Beside::Place(1)), "behind the one held");
        // Its harness cannot be used: said beside the state last stated (page.md section 9).
        let since = UNIX_EPOCH + Duration::from_secs(60);
        (a.unusable_reason, a.unusable_since) = (Some("quota".into()), Some(since));
        assert_eq!(said(&held, &line, &a, true, false).unwrap(), Said { beside: Some(Beside::Unusable { reason: "quota".into(), since }), ..s.clone() });
        a.state = AgentState::Lost;
        assert_eq!(said(&held, &line, &a, true, false).unwrap().beside, Some(Beside::Agent { state: AgentState::Lost, started: true }), "its state first");
    }

    #[test]
    fn a_waiting_stop_answer_or_close_has_no_place() {
        let a = agent(AgentState::Working, 1);
        for kind in [Kind::Stop, Kind::Answer, Kind::Close] {
            let r = row(&a, kind, 200, 1, State::Waiting, None);
            let s = said(&r, &open(&[&r]), &a, false, false).unwrap();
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
        let line = open(&[]);
        for (state, why, word) in cases {
            let r = row(&a, Kind::Message, 1000, 1, state, why);
            let s = said(&r, &line, &a, true, true).unwrap();
            assert_eq!((s.word, s.reason.as_deref(), s.since), (word, why, None), "{state:?}");
            let late = if state == State::TakenBack { None } else { Some(TakeBack::TooLate) };
            assert_eq!(s.take_back, late, "{state:?}");
            assert_eq!(said(&r, &line, &a, true, false).unwrap().take_back, None, "{state:?}: nothing asked, nothing offered");
        }
        let unknown = said(&row(&a, Kind::Message, 1000, 1, State::Unknown, None), &line, &a, false, false).unwrap();
        assert_eq!(unknown.beside, Some(Beside::Agent { state: AgentState::Idle, started: true }), "the agent's state beside it");
    }

    #[test]
    fn a_row_read_apart_from_its_line_or_its_agent_is_a_fault() {
        let a = agent(AgentState::Idle, 1);
        let r = row(&a, Kind::Message, 1000, 1, State::Waiting, None);
        assert!(said(&r, &open(&[]), &a, false, false).is_err(), "a waiting message its line does not hold");
        assert!(said(&r, &open(&[&r]), &agent(AgentState::Idle, 1), false, false).is_err(), "another agent's row");
    }
}
