//! delivery.md section 4, one case per transition row, named by the row's number: the
//! state before, each kind the row lists, the event, and what the one transition function
//! gives. A case names its row; the function says which rows it applied, so a case that
//! reaches another row fails. The kinds a row does not list reach no row on its evidence.
//! The last tests hold the table of `delivery::ROWS` against the document's, and every
//! arrow the function gives against `ROWS`, combination by combination.

mod node;

use workriver::delivery::{Change, Event, Kind, NotWritten, Object, ROWS, Reason, Report, Sender, State, evidence, step};
use workriver::ids::AgentId;

use Kind::{Answer as A, Close as C, Message as M, Stop as St};
use State::*;

const ALL: [Kind; 4] = [M, A, St, C];

fn agent() -> AgentId {
    AgentId::parse("0193a000-0000-7000-8000-0000000000a1").unwrap()
}

fn user() -> Sender {
    Sender::User
}

/// The one change the function gives, which must be by `row` (and row 24 when it tells).
fn by(row: &str, from: Option<State>, kind: Kind, event: &Event, sender: Sender) -> Change {
    let c = step(from, kind, event, &sender).unwrap_or_else(|| panic!("row {row}: no arrow from {from:?} for {kind:?} on {event:?}"));
    assert_eq!(c.rows[0], row, "row {row}, {kind:?}: {c:?}");
    c
}

fn to(row: &str, from: Option<State>, kind: Kind, event: &Event) -> Change {
    by(row, from, kind, event, user())
}

/// The kinds of `row` in `ROWS`, and that every other kind reaches no row on `event` from
/// `from`.
fn kinds(row: &str, from: Option<State>, event: &Event) -> Vec<Kind> {
    let listed = ROWS.iter().find(|r| r.id == row).unwrap().kinds();
    for k in ALL.into_iter().filter(|k| !listed.contains(k)) {
        assert!(step(from, k, event, &user()).is_none_or(|c| c.rows[0] != row), "row {row} does not list {k:?}");
    }
    listed
}

fn written(role: bool, object: Object) -> Event {
    Event::Written { role, object }
}

#[test]
fn row_01_written_for_an_agent_waits() {
    let e = written(false, Object::There(agent()));
    for k in kinds("1", None, &e) {
        let c = to("1", None, k, &e);
        assert_eq!((c.to, c.agent.clone(), c.more, c.notify), (Some(Waiting), Some(Some(agent())), true, false), "{k:?}");
        assert_eq!(c.agent_closed, k == C, "a close's row is the record of it, and what waits for its agent ends in its unit");
    }
}

#[test]
fn row_02_written_for_a_role_is_unclaimed() {
    for object in [Object::NoHolder, Object::There(agent())] {
        let e = written(true, object);
        for k in kinds("2", None, &e) {
            let c = to("2", None, k, &e);
            assert_eq!((c.to, c.agent.clone()), (Some(Unclaimed), None), "B1: the object is not fixed when written");
        }
    }
}

#[test]
fn row_03_a_role_with_a_holder_fixes_the_object() {
    let e = Event::Claim(agent());
    for k in kinds("3", Some(Unclaimed), &e) {
        let c = to("3", Some(Unclaimed), k, &e);
        assert_eq!((c.to, c.agent.clone(), c.more), (Some(Waiting), Some(Some(agent())), true));
    }
}

#[test]
fn row_04_an_unclaimed_message_taken_back() {
    for k in kinds("4", Some(Unclaimed), &Event::TakeBack) {
        let c = to("4", Some(Unclaimed), k, &Event::TakeBack);
        assert_eq!((c.to, c.notify), (Some(TakenBack), false), "taking back is the sender's own act: nobody is told");
    }
}

#[test]
fn row_05_a_death_leaves_an_unclaimed_message() {
    for k in kinds("5", Some(Unclaimed), &Event::Death) {
        assert_eq!(to("5", Some(Unclaimed), k, &Event::Death).to, None);
    }
}

#[test]
fn row_06a_written_when_the_object_is_gone_is_moot() {
    let e = written(false, Object::Gone(vec![Reason::RequestEnded, Reason::AgentClosed]));
    for k in kinds("6a", None, &e) {
        let c = to("6a", None, k, &e);
        assert_eq!((c.to, c.reason), (Some(Moot), Some(Reason::AgentClosed)), "of several reasons, the first in section 4.1's order");
        assert_eq!(c.rows, ["6a", "24"]);
    }
    let c = to("6a", None, M, &written(true, Object::Gone(vec![Reason::IntentAbandoned])));
    assert_eq!((c.to, c.reason), (Some(Moot), Some(Reason::IntentAbandoned)), "a role's message too");
    let c = by("6a", None, M, &written(false, Object::Gone(vec![Reason::NotVisible])), Sender::System);
    assert_eq!((c.rows.clone(), c.notify), (vec!["6a"], false), "the system is nobody to tell");
}

#[test]
fn row_06c_a_close_of_a_start_already_closed_is_in_effect() {
    let e = written(false, Object::Done);
    for k in kinds("6c", None, &e) {
        let c = to("6c", None, k, &e);
        assert_eq!((c.to, c.settle, c.agent_closed), (Some(Effect), false, false), "nothing is attempted, and a completion inherited settles nothing");
    }
    for k in kinds("6c", Some(Waiting), &Event::CloseDone) {
        let c = to("6c", Some(Waiting), k, &Event::CloseDone);
        assert_eq!((c.to, c.settle), (Some(Effect), false));
    }
}

#[test]
fn row_07_a_take_hands_it() {
    let e = Event::Hand { generation: 1, daemon: false };
    for k in kinds("7", Some(Waiting), &e) {
        let c = to("7", Some(Waiting), k, &e);
        assert_eq!((c.to, c.sweep, c.more), (Some(Handed), false, false));
    }
}

#[test]
fn row_08_a_waiting_message_taken_back() {
    for k in kinds("8", Some(Waiting), &Event::TakeBack) {
        let c = to("8", Some(Waiting), k, &Event::TakeBack);
        assert_eq!((c.to, c.notify), (Some(TakenBack), false));
    }
}

#[test]
fn row_09_the_object_is_gone() {
    let e = Event::Gone(Reason::AgentClosed);
    for k in kinds("9", Some(Waiting), &e) {
        let c = to("9", Some(Waiting), k, &e);
        assert_eq!((c.to, c.reason, c.rows.clone()), (Some(Moot), Some(Reason::AgentClosed), vec!["9", "24"]), "{k:?}");
    }
    let c = to("9", Some(Unclaimed), M, &Event::Gone(Reason::IntentAbandoned));
    assert_eq!((c.to, c.reason), (Some(Moot), Some(Reason::IntentAbandoned)), "a role's channel ended");
    let c = to("9", Some(Waiting), M, &Event::HolderGone);
    assert_eq!((c.to, c.agent.clone(), c.notify), (Some(Unclaimed), Some(None), false), "a role's message goes back unclaimed, its numbers kept");
    // The sidecar of the start is gone: an answer's request and a stop's turn went with it.
    assert_eq!(to("9", Some(Waiting), A, &Event::HarnessGone).reason, Some(Reason::RequestEnded));
    assert_eq!(to("9", Some(Waiting), St, &Event::HarnessGone).reason, Some(Reason::TurnEnded));
}

#[test]
fn row_10_a_waiting_message_or_close_keeps_waiting() {
    for e in [Event::Death, Event::HarnessGone] {
        for k in kinds("10", Some(Waiting), &e) {
            let c = to("10", Some(Waiting), k, &e);
            assert_eq!((c.to, c.more), (None, false), "{k:?} {e:?}: a waiting message belongs to the agent");
        }
    }
}

#[test]
fn row_12_the_same_sidecar_connects_again() {
    for k in kinds("12", Some(Handed), &Event::Reconnect) {
        assert_eq!(to("12", Some(Handed), k, &Event::Reconnect).to, None);
    }
}

#[test]
fn row_13_an_answer_or_a_close_takes_effect() {
    let c = to("13", Some(Handed), A, &Event::Report(Report::Answered));
    assert_eq!((c.to, c.settle, c.more), (Some(Effect), true, true), "an answer settles what waits on its request");
    let c = to("13", Some(Handed), C, &Event::CloseDone);
    assert_eq!((c.to, c.settle), (Some(Effect), false), "the start's `closed` settles through its own entry");
    kinds("13", Some(Handed), &Event::Report(Report::Answered));
}

#[test]
fn row_14_refused_is_no_effect() {
    let e = Event::Report(Report::Refused);
    for k in kinds("14", Some(Handed), &e) {
        let c = to("14", Some(Handed), k, &e);
        assert_eq!((c.to, c.reason, c.rows.clone(), c.more), (Some(NoEffect), Some(Reason::Refused), vec!["14", "24"], true));
    }
}

#[test]
fn row_14a_no_attempt_made() {
    // A message whose harness was gone or with another in progress: back to waiting, its
    // numbers kept, and `more` for the next take.
    for (k, n) in [(M, NotWritten::HarnessGone), (M, NotWritten::InProgress)] {
        let c = to("14a", Some(Handed), k, &Event::Report(Report::NotWritten(n)));
        assert_eq!((c.to, c.notify, c.more), (Some(Waiting), false, true), "{k:?} {n:?}");
    }
    // Nothing would hand it again: `moot`, and its sender told.
    for (k, n, r) in [
        (M, NotWritten::CannotRead, Reason::CannotRead),
        (A, NotWritten::CannotRead, Reason::CannotRead),
        (St, NotWritten::CannotRead, Reason::CannotRead),
        (C, NotWritten::CannotRead, Reason::CannotRead),
        (A, NotWritten::InProgress, Reason::InProgress),
        (St, NotWritten::InProgress, Reason::InProgress),
        (St, NotWritten::NothingToStop, Reason::NothingToStop),
    ] {
        let c = to("14a", Some(Handed), k, &Event::Report(Report::NotWritten(n)));
        assert_eq!((c.to, c.reason, c.rows.clone()), (Some(Moot), Some(r), vec!["14a", "24"]), "{k:?} {n:?}");
    }
    // No sidecar reports a close in progress: it is in no row.
    assert!(step(Some(Handed), C, &Event::Report(Report::NotWritten(NotWritten::InProgress)), &user()).is_none());
}

#[test]
fn row_15_in_doubt_is_unknown() {
    let e = Event::Report(Report::InDoubt);
    for k in kinds("15", Some(Handed), &e) {
        let c = to("15", Some(Handed), k, &e);
        assert_eq!((c.to, c.rows.clone()), (Some(Unknown), vec!["15", "24"]));
    }
}

#[test]
fn row_16_the_object_went_first() {
    for k in kinds("16", Some(Handed), &Event::Report(Report::NotWritten(NotWritten::Closed))) {
        let c = to("16", Some(Handed), k, &Event::Report(Report::NotWritten(NotWritten::Closed)));
        assert_eq!((c.to, c.reason), (Some(Moot), Some(Reason::AgentClosed)), "{k:?}: it read a close first");
    }
    for n in [NotWritten::RequestEnded, NotWritten::HarnessGone] {
        assert_eq!(to("16", Some(Handed), A, &Event::Report(Report::NotWritten(n))).reason, Some(Reason::RequestEnded));
    }
    for r in [Report::AlreadyEnded, Report::NotWritten(NotWritten::HarnessGone)] {
        assert_eq!(to("16", Some(Handed), St, &Event::Report(r)).reason, Some(Reason::TurnEnded), "the turn had ended before the interrupt");
    }
}

#[test]
fn row_17_what_was_handed_to_a_start_that_is_gone_is_unknown() {
    // The start's end, one entry however it is known: `stopped`, `closed`, a death.
    for k in kinds("17", Some(Handed), &Event::HarnessGone) {
        let c = to("17", Some(Handed), k, &Event::HarnessGone);
        assert_eq!((c.to, c.reason, c.rows.clone(), c.sweep), (Some(Unknown), None, vec!["17", "24"], false), "{k:?}: nothing is read of what it left");
    }
    assert!(step(Some(Handed), C, &Event::HarnessGone, &user()).is_none(), "a close: its own evidence or the data service decides");
}

#[test]
fn row_18_the_data_service_attempts_a_dead_start_s_close() {
    let c = to("18", Some(Waiting), C, &Event::Hand { generation: 1, daemon: true });
    assert_eq!((c.to, c.sweep), (Some(Handed), true));
    let c = to("18", Some(Handed), C, &Event::Dead);
    assert_eq!((c.to, c.sweep, c.notify), (Some(Handed), true, false), "a close handed to a sidecar that died is the sweep's");
    for k in [M, A, St] {
        assert!(step(Some(Waiting), k, &Event::Hand { generation: 1, daemon: true }, &user()).is_none(), "{k:?}: only a close is the data service's");
        assert!(step(Some(Handed), k, &Event::Dead, &user()).is_none(), "{k:?}: its start's end is row 17");
    }
}

#[test]
fn row_18a_the_sweep_ended_what_the_start_left() {
    for k in kinds("18a", Some(Handed), &Event::Swept) {
        let c = to("18a", Some(Handed), k, &Event::Swept);
        assert_eq!((c.to, c.settle), (Some(Effect), true));
    }
}

#[test]
fn row_19_a_death_leaves_what_is_handed() {
    for k in kinds("19", Some(Handed), &Event::Death) {
        assert_eq!(to("19", Some(Handed), k, &Event::Death).to, None);
    }
}

#[test]
fn row_20_a_handed_message_cannot_be_taken_back() {
    for k in kinds("20", Some(Handed), &Event::TakeBack) {
        assert_eq!(to("20", Some(Handed), k, &Event::TakeBack).to, None, "the answer says: already handed");
    }
}

#[test]
fn row_21_any_evidence_whichever_comes_first() {
    for r in [Report::Prompted { turn: 4 }, Report::Used { turn: 4 }] {
        let c = to("21", Some(Handed), M, &Event::Report(r));
        assert_eq!((c.to, c.turn, c.settle, c.more), (Some(Effect), Some(4), false, true), "a message's turn is the one its evidence names");
    }
    let c = to("21", Some(Handed), St, &Event::Report(Report::Interrupted));
    assert_eq!((c.to, c.turn, c.settle), (Some(Effect), None, true), "a stop settles the stops of its turn");
    kinds("21", Some(Handed), &Event::Report(Report::Prompted { turn: 4 }));
    // Later evidence on an end that is not `unknown` changes nothing.
    for from in [Effect, NoEffect, Moot, TakenBack] {
        assert!(step(Some(from), M, &Event::Report(Report::Used { turn: 5 }), &user()).is_none(), "{from:?}");
    }
}

#[test]
fn row_24_the_sender_is_told_of_an_end_that_is_not_effect() {
    let c = to("14", Some(Handed), M, &Event::Report(Report::Refused));
    assert!(c.notify && c.rows == ["14", "24"]);
    let c = by("14", Some(Handed), M, &Event::Report(Report::Refused), Sender::Agent(agent()));
    assert!(c.notify, "an agent is told too");
    let c = by("14", Some(Handed), M, &Event::Report(Report::Refused), Sender::System);
    assert!(!c.notify && c.rows == ["14"], "the system is nobody to tell");
    for row in ["6a", "9", "14", "14a", "15", "16", "17"] {
        assert!(ROWS.iter().any(|r| r.id == row), "row {row} is one row 24 follows");
    }
}

#[test]
fn row_25_evidence_after_unknown_is_effect() {
    let c = to("25", Some(Unknown), M, &Event::Report(Report::Used { turn: 7 }));
    assert_eq!((c.to, c.turn), (Some(Effect), Some(7)));
    assert_eq!(to("25", Some(Unknown), A, &Event::Report(Report::Answered)).to, Some(Effect));
    assert_eq!(to("25", Some(Unknown), St, &Event::Report(Report::Interrupted)).to, Some(Effect));
    kinds("25", Some(Unknown), &Event::Report(Report::Answered));
}

/// Every event the function is given, of every shape.
fn events() -> Vec<Event> {
    let objects = [Object::There(agent()), Object::NoHolder, Object::Gone(vec![Reason::AgentClosed]), Object::Done];
    let mut all = Vec::new();
    for role in [false, true] {
        for o in &objects {
            all.push(written(role, o.clone()));
        }
    }
    all.extend([
        Event::Claim(agent()),
        Event::HolderGone,
        Event::TakeBack,
        Event::Gone(Reason::AgentClosed),
        Event::CloseDone,
        Event::HarnessGone,
        Event::Death,
        Event::Reconnect,
        Event::Hand { generation: 1, daemon: false },
        Event::Hand { generation: 1, daemon: true },
        Event::Dead,
        Event::Swept,
    ]);
    for r in [Report::Prompted { turn: 1 }, Report::Interrupted, Report::AlreadyEnded, Report::Answered, Report::Refused, Report::InDoubt, Report::Used { turn: 1 }] {
        all.push(Event::Report(r));
    }
    for n in [NotWritten::Closed, NotWritten::HarnessGone, NotWritten::RequestEnded, NotWritten::CannotRead, NotWritten::InProgress, NotWritten::NothingToStop] {
        all.push(Event::Report(Report::NotWritten(n)));
    }
    all
}

/// Every arrow the function gives, from every state, of every kind, on every event, is one
/// combination (from, kind, evidence, to) of a row of `ROWS`, and every combination of
/// `ROWS` is given: the function's arrows and the table's are the same set. Each is from and
/// to states the document's B2 table says a delivery of its kind can be in. Row 24 goes with
/// another row, from the end that row writes.
#[test]
fn the_function_s_arrows_are_the_table_s_combinations() {
    use std::collections::BTreeSet;
    let b2 = node::doc::kinds_of_states();
    let can_be = |s: Option<State>, k: Kind| s.is_none_or(|s| b2.iter().any(|(state, kinds)| *state == s && kinds.contains(&k)));
    let froms = [None, Some(Unclaimed), Some(Waiting), Some(Handed), Some(Effect), Some(NoEffect), Some(Unknown), Some(TakenBack), Some(Moot)];
    let mut given = BTreeSet::new();
    for from in froms {
        for k in ALL {
            for e in events() {
                for s in [user(), Sender::System] {
                    let Some(c) = step(from, k, &e, &s) else { continue };
                    let ev = evidence(k, &e).unwrap().name();
                    let row = ROWS.iter().find(|r| r.id == c.rows[0]).unwrap_or_else(|| panic!("row {} is not in ROWS", c.rows[0]));
                    assert!(row.has(from, k, ev, c.to), "{from:?} {k:?} {e:?} ({ev}) gives {c:?}: no combination of row {}", row.id);
                    assert!(can_be(from, k) && can_be(c.to, k), "{from:?} {k:?} {e:?} gives {c:?}: a state B2 does not give {k:?}");
                    given.insert((row.id, from, k, ev, c.to));
                    if c.notify {
                        assert_eq!(c.rows.get(1), Some(&"24"));
                        let row24 = ROWS.iter().find(|r| r.id == "24").unwrap();
                        assert!(row24.has(c.to, k, "", None), "{c:?}: row 24 from that end");
                    }
                }
            }
        }
    }
    let mut table = BTreeSet::new();
    for row in ROWS.iter().filter(|r| r.id != "24") {
        for a in row.arrows {
            for k in a.kinds {
                table.insert((row.id, a.from, *k, a.evidence, a.to));
            }
        }
    }
    let missing: Vec<_> = table.difference(&given).collect();
    assert!(missing.is_empty(), "combinations of ROWS no event gives: {missing:?}");
    assert_eq!(given, table);
    eprintln!("{} arrows, {} rows", given.len(), ROWS.len());
}

/// No end moves but `unknown`, and only by row 25.
#[test]
fn an_end_moves_only_from_unknown_on_evidence() {
    for from in [Effect, NoEffect, TakenBack, Moot, Unknown] {
        for k in ALL {
            for e in events() {
                if let Some(c) = step(Some(from), k, &e, &user()) {
                    assert!(c.to.is_none() || (from == Unknown && c.rows[0] == "25"), "{from:?} {k:?} {e:?} gives {c:?}");
                }
            }
        }
    }
}

fn sorted<T: Ord>(mut v: Vec<T>) -> Vec<T> {
    v.sort();
    v
}

/// `ROWS` is section 4's table: the same row numbers, and for each its From, Kinds and To.
#[test]
fn the_rows_are_the_documents() {
    let doc = node::doc::rows();
    assert_eq!(doc.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ROWS.iter().map(|r| r.id).collect::<Vec<_>>());
    for (d, row) in doc.iter().zip(ROWS) {
        assert_eq!(sorted(d.kinds.clone()), row.kinds(), "row {}: kinds", row.id);
        assert_eq!(sorted(d.to.clone()), row.tos(), "row {}: to", row.id);
        if row.id != "24" {
            assert_eq!(sorted(d.from.clone()), row.froms(), "row {}: from", row.id);
        }
    }
}
