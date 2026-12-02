//! delivery.md section 4, one case per transition row, named by the row's number: the
//! state before, the kind, the event, and what the one transition function gives. A case
//! names its row; the function says which rows it applied, so a case that reaches another
//! row fails. The last test holds the table of `delivery::ROWS` against the document's.

mod node;

use workriver::delivery::{Change, Event, File, Kind, NotWritten, Object, ROWS, Reason, Report, Sender, State, TurnEnd, step, teaches};
use workriver::ids::AgentId;

use Kind::{Answer as A, Close as C, Message as M, Stop as St};
use State::*;

fn agent() -> AgentId {
    AgentId::parse("0193a000-0000-7000-8000-0000000000a1").unwrap()
}

fn user() -> Sender {
    Sender::User
}

/// The one change the function gives, which must be by `row` (and row 24 when it tells).
fn by(row: &str, from: Option<State>, kind: Kind, event: Event, sender: Sender) -> Change {
    let c = step(from, kind, &event, &sender).unwrap_or_else(|| panic!("row {row}: no arrow from {from:?} for {kind:?} on {event:?}"));
    assert_eq!(c.rows[0], row, "row {row}: {c:?}");
    c
}

fn to(row: &str, from: Option<State>, kind: Kind, event: Event) -> Change {
    by(row, from, kind, event, user())
}

#[test]
fn row_01_written_for_an_agent_waits() {
    for k in [M, A, St, C] {
        assert_eq!(to("1", None, k, Event::Written { role: false }).to, Some(Waiting));
    }
}

#[test]
fn row_02_written_for_a_role_is_unclaimed() {
    assert_eq!(to("2", None, M, Event::Written { role: true }).to, Some(Unclaimed));
    assert!(step(None, A, &Event::Written { role: true }, &user()).is_none(), "only a message is written for a role");
}

#[test]
fn row_03_a_role_with_a_holder_fixes_the_object() {
    let c = to("3", Some(Unclaimed), M, Event::Claim(agent()));
    assert_eq!((c.to, c.agent.clone(), c.more), (Some(Waiting), Some(Some(agent())), true));
}

#[test]
fn row_04_an_unclaimed_message_taken_back() {
    let c = to("4", Some(Unclaimed), M, Event::TakeBack);
    assert_eq!((c.to, c.notify), (Some(TakenBack), false), "taking back is the sender's own act: nobody is told");
}

#[test]
fn row_05_a_death_leaves_an_unclaimed_message() {
    assert_eq!(to("5", Some(Unclaimed), M, Event::Death).to, None);
}

#[test]
fn row_06_arrival_gives_the_row_and_a_close_fences() {
    let c = to("6", None, M, Event::Arrive { void: false, object: Object::There(agent()) });
    assert_eq!((c.to, c.agent.clone(), c.fence, c.more), (Some(Waiting), Some(Some(agent())), false, true));
    assert_eq!(to("6", None, M, Event::Arrive { void: false, object: Object::NoHolder }).to, Some(Unclaimed));
    let c = to("6", None, C, Event::Arrive { void: false, object: Object::There(agent()) });
    assert_eq!((c.to, c.fence), (Some(Waiting), true), "a close waits and fences in its arrival's unit");
}

#[test]
fn row_06a_arrival_of_a_thing_whose_object_is_gone() {
    let c = to("6a", None, A, Event::Arrive { void: false, object: Object::Gone(vec![Reason::RequestEnded, Reason::AgentClosed]) });
    assert_eq!((c.to, c.reason), (Some(Moot), Some(Reason::AgentClosed)), "of several reasons, the first in section 4.1's order");
    assert_eq!(c.rows, ["6a", "24"]);
}

#[test]
fn row_06b_arrival_with_a_take_back_asked() {
    let c = to("6b", None, C, Event::Arrive { void: true, object: Object::There(agent()) });
    assert_eq!((c.to, c.fence, c.notify), (Some(TakenBack), false, false), "a close taken back fences nothing");
}

#[test]
fn row_06c_a_close_of_a_closed_generation_is_known_true() {
    let c = to("6c", None, C, Event::Arrive { void: false, object: Object::Done });
    assert_eq!((c.to, c.fence), (Some(Effect), false));
    let inherited = to("6c", Some(Waiting), C, Event::CloseDone);
    assert_eq!((inherited.to, inherited.settle), (Some(Effect), false), "a completion it inherits settles nothing of its own");
    assert!(step(Some(Waiting), M, &Event::CloseDone, &user()).is_none());
}

#[test]
fn row_07_a_take_hands_and_records_the_generation() {
    for k in [M, A, St, C] {
        let c = to("7", Some(Waiting), k, Event::Hand { generation: 3, daemon: false });
        assert_eq!((c.to, c.handed_to), (Some(Handed), Some(3)));
    }
}

#[test]
fn row_08_a_waiting_thing_taken_back() {
    assert_eq!(to("8", Some(Waiting), A, Event::TakeBack).to, Some(TakenBack));
    let c = to("8", Some(Waiting), C, Event::TakeBack);
    assert_eq!((c.to, c.unfence), (Some(TakenBack), true));
}

#[test]
fn row_09_its_object_is_gone() {
    let c = to("9", Some(Waiting), St, Event::Gone(Reason::TurnEnded));
    assert_eq!((c.to, c.reason, c.notify), (Some(Moot), Some(Reason::TurnEnded), true));
    assert_eq!(to("9", Some(Unclaimed), M, Event::Gone(Reason::IntentAbandoned)).to, Some(Moot));
    let c = to("9", Some(Waiting), M, Event::HolderGone);
    assert_eq!((c.to, c.agent.clone(), c.notify), (Some(Unclaimed), Some(None), false), "a role's message goes back, not fixed again");
    assert_eq!(to("9", Some(Waiting), A, Event::HarnessGone).reason, Some(Reason::RequestEnded), "the request went with the harness");
    assert_eq!(to("9", Some(Waiting), St, Event::HarnessGone).reason, Some(Reason::TurnEnded));
    assert!(step(Some(Waiting), A, &Event::Death, &user()).is_none(), "a death with no evidence that the harness is gone ends nothing");
    assert!(step(Some(Waiting), C, &Event::Gone(Reason::AgentRestarted), &user()).is_none(), "a waiting close is not row 9");
}

#[test]
fn row_10_a_death_leaves_a_waiting_message_or_close() {
    assert_eq!(to("10", Some(Waiting), M, Event::Death).to, None);
    assert_eq!(to("10", Some(Waiting), C, Event::Death).to, None);
    assert_eq!(to("10", Some(Waiting), M, Event::HarnessGone).to, None, "a message waits for its agent");
    assert_eq!(to("10", Some(Waiting), C, Event::HarnessGone).to, None, "a close is about the processes: its own evidence or the daemon decides");
}

#[test]
fn row_11_the_echo_makes_a_message_taken() {
    let c = to("11", Some(Handed), M, Event::Report(Report::Prompted { turn: 4 }));
    assert_eq!((c.to, c.more), (Some(Taken), false), "taken is not an end: nothing new can be taken");
    // The turn is taught only by what is evidence for the delivery's kind and state.
    assert_eq!(teaches(M, Handed, &Report::Prompted { turn: 4 }), Some(4));
    assert_eq!(teaches(M, Unknown, &Report::Prompted { turn: 4 }), Some(4), "a late echo binds its turn");
    assert_eq!(teaches(St, Handed, &Report::Prompted { turn: 4 }), None, "an echo is no evidence about a stop");
    assert_eq!(teaches(M, Taken, &Report::Prompted { turn: 4 }), None);
    assert_eq!(teaches(M, Unknown, &Report::Used { turn: 4 }), None, "a used is matched, never learned");
    let c = to("11", Some(Handed), St, Event::Report(Report::Interrupted));
    assert_eq!(c.to, Some(Taken), "a stop's first step: the interrupt was written");
}

#[test]
fn row_12_the_same_sidecar_connecting_again_changes_nothing() {
    assert_eq!(to("12", Some(Handed), C, Event::Reconnect).to, None);
    assert_eq!(to("12", Some(Taken), M, Event::Reconnect).to, None);
}

#[test]
fn row_13_the_kinds_evidence_of_done() {
    let c = to("13", Some(Handed), A, Event::Report(Report::Answered));
    assert_eq!((c.to, c.settle, c.more), (Some(Effect), true, true), "an attempt ended: what waited behind it may be taken");
    assert!(!to("9", Some(Waiting), A, Event::HarnessGone).more, "an end of what only waited frees nothing");
    let closed = to("13", Some(Handed), C, Event::CloseDone);
    assert_eq!((closed.to, closed.settle), (Some(Effect), false), "the generation known closed: every close of it is true, none settles of its own");
    for by_this in [true, false] {
        for how in [TurnEnd::Finished, TurnEnd::Interrupted, TurnEnd::Unknown] {
            assert!(step(Some(Handed), St, &Event::Report(Report::TurnEnded { how, by_this }), &user()).is_none(), "a stop not yet written is not decided by its turn's end");
        }
    }
}

#[test]
fn row_14_refused_outright() {
    let c = to("14", Some(Handed), M, Event::Report(Report::Refused));
    assert_eq!((c.to, c.reason, c.rows.clone()), (Some(NoEffect), Some(Reason::Refused), vec!["14", "24"]));
    assert_eq!(to("14", Some(Handed), St, Event::Report(Report::Refused)).reason, Some(Reason::Refused));
}

#[test]
fn row_14a_no_attempt_was_made_so_it_waits_again() {
    let c = to("14a", Some(Handed), M, Event::Report(Report::NotWritten(NotWritten::HarnessGone)));
    assert_eq!((c.to, c.not_made, c.handed_to, c.notify, c.more), (Some(Waiting), true, None, false, true), "handed_to is kept: it is not written again");
    for k in [M, A, St, C] {
        assert_eq!(to("14a", Some(Handed), k, Event::Report(Report::NotWritten(NotWritten::CannotRead))).to, Some(Waiting));
        assert_eq!(to("14a", Some(Handed), k, Event::Report(Report::NotWritten(NotWritten::InProgress))).to, Some(Waiting));
    }
}

#[test]
fn row_15_in_doubt_is_unknown() {
    assert_eq!(to("15", Some(Handed), St, Event::Report(Report::InDoubt)).to, Some(Unknown));
}

#[test]
fn row_16_the_object_went_before_the_attempt() {
    assert_eq!(to("16", Some(Handed), M, Event::Report(Report::NotWritten(NotWritten::Closed))).reason, Some(Reason::AgentClosed));
    assert_eq!(to("16", Some(Handed), St, Event::Report(Report::AlreadyEnded)).reason, Some(Reason::TurnEnded));
    assert_eq!(to("16", Some(Handed), A, Event::Report(Report::NotWritten(NotWritten::RequestEnded))).reason, Some(Reason::RequestEnded));
    assert_eq!(to("16", Some(Handed), A, Event::Report(Report::NotWritten(NotWritten::HarnessGone))).reason, Some(Reason::RequestEnded));
    assert_eq!(to("16", Some(Handed), St, Event::Report(Report::NotWritten(NotWritten::HarnessGone))).reason, Some(Reason::TurnEnded));
}

#[test]
fn row_17_a_dead_generation_is_decided_by_its_file() {
    let dead = |from, k, f| to("17", Some(from), k, Event::Dead(f));
    let proves = |r: Vec<Report>| File::Proves(r);
    let c = dead(Handed, M, File::NoMark);
    assert_eq!((c.to, c.not_made, c.notify), (Some(Waiting), true, false));
    assert_eq!(dead(Handed, M, File::Marked).to, Some(Unknown));
    assert_eq!(dead(Taken, M, proves(vec![Report::Prompted { turn: 2 }])).to, Some(Unknown), "the echo, the turn's end not noted");
    assert_eq!(dead(Taken, M, File::NoMark).to, Some(Unknown), "a taken message's echo is known already");
    assert_eq!(dead(Handed, A, File::NoMark).reason, Some(Reason::RequestEnded));
    assert_eq!(dead(Handed, St, File::NoMark).reason, Some(Reason::TurnEnded));
    assert_eq!(dead(Handed, St, File::Marked).to, Some(Unknown));
    assert_eq!(dead(Handed, A, File::Unreadable).to, Some(Unknown));
    assert_eq!(dead(Taken, St, File::NoMark).to, Some(Unknown), "a taken stop's interrupt is known written");
    // What the action row proves, in a report's terms: the same evidence a living sidecar
    // gives (B3), so row 17 gives `effect` and `no_effect` too.
    let both = vec![Report::Prompted { turn: 2 }, Report::Used { turn: 2 }];
    let c = dead(Handed, M, proves(both.clone()));
    assert_eq!((c.to, c.notify), (Some(Effect), false), "the output the row joins to its echo: it took effect");
    assert_eq!(dead(Taken, M, proves(both)).to, Some(Effect));
    assert_eq!(dead(Handed, A, proves(vec![Report::Answered])).to, Some(Effect));
    let c = dead(Handed, M, proves(vec![Report::Refused]));
    assert_eq!((c.to, c.reason, c.notify), (Some(NoEffect), Some(Reason::Refused), true));
    let c = dead(Handed, M, proves(vec![Report::NotWritten(NotWritten::HarnessGone)]));
    assert_eq!((c.to, c.not_made), (Some(Waiting), true), "not written, its harness gone: a later generation's");
    assert_eq!(dead(Handed, St, proves(vec![Report::AlreadyEnded])).reason, Some(Reason::TurnEnded));
    assert_eq!(dead(Handed, M, proves(vec![Report::InDoubt])).to, Some(Unknown));
    assert_eq!(by("18", Some(Handed), C, Event::Dead(File::NoMark), user()).to, Some(Handed), "a close is rows 18 and 18a");
}

#[test]
fn row_17a_handed_on_a_former_page_machine() {
    assert_eq!(to("17a", Some(Taken), M, Event::NotKnowable).to, Some(Unknown));
    assert_eq!(to("17a", Some(Handed), A, Event::NotKnowable).to, Some(Unknown));
}

#[test]
fn row_18_the_daemon_makes_a_close_of_a_dead_generation() {
    let c = to("18", Some(Waiting), C, Event::Hand { generation: 2, daemon: true });
    assert_eq!((c.to, c.handed_to, c.sweep), (Some(Handed), Some(2), true));
    assert!(step(Some(Waiting), M, &Event::Hand { generation: 2, daemon: true }, &user()).is_none(), "only a close is the daemon's to make");
    let c = to("18", Some(Handed), C, Event::Dead(File::Unreadable));
    assert_eq!((c.to, c.sweep, c.notify), (Some(Handed), true, false), "a close handed to the dead generation stays handed, and the sweep starts");
}

#[test]
fn row_18a_the_sweep_ends_a_close() {
    let c = to("18a", Some(Handed), C, Event::Swept);
    assert_eq!((c.to, c.settle), (Some(Effect), true));
}

#[test]
fn row_19_the_daemon_dies() {
    assert_eq!(to("19", Some(Handed), A, Event::Death).to, None);
    assert_eq!(to("19", Some(Taken), M, Event::Death).to, None);
}

#[test]
fn row_20_a_handed_thing_cannot_be_taken_back() {
    assert_eq!(to("20", Some(Handed), M, Event::TakeBack).to, None);
    assert_eq!(to("20", Some(Taken), M, Event::TakeBack).to, None);
}

#[test]
fn row_21_the_first_output_is_effect() {
    assert_eq!(to("21", Some(Taken), M, Event::Report(Report::Used { turn: 1 })).to, Some(Effect));
    let c = to("21", Some(Taken), St, Event::Report(Report::TurnEnded { how: TurnEnd::Interrupted, by_this: true }));
    assert_eq!((c.to, c.settle), (Some(Effect), true), "a stop's second step: its turn ended interrupted by it");
}

#[test]
fn row_22_the_turn_ended_with_no_output() {
    let ended = |how| to("22", Some(Taken), M, Event::Report(Report::TurnEnded { how, by_this: true })).reason;
    assert_eq!(ended(TurnEnd::Finished), Some(Reason::NoOutput));
    assert_eq!(ended(TurnEnd::Interrupted), Some(Reason::Stopped));
    for how in [TurnEnd::Finished, TurnEnd::Interrupted] {
        let c = to("22", Some(Taken), St, Event::Report(Report::TurnEnded { how, by_this: false }));
        assert_eq!((c.to, c.reason), (Some(NoEffect), Some(Reason::EndedOtherwise)), "decision 120");
    }
}

#[test]
fn row_23_the_harness_went_with_no_output_seen() {
    assert_eq!(to("23", Some(Taken), M, Event::Report(Report::TurnEnded { how: TurnEnd::Unknown, by_this: true })).to, Some(Unknown));
    for by_this in [true, false] {
        assert_eq!(to("23", Some(Taken), St, Event::Report(Report::TurnEnded { how: TurnEnd::Unknown, by_this })).to, Some(Unknown));
    }
}

#[test]
fn row_24_whoever_sent_it_is_told_and_the_system_is_nobody() {
    let gone = || Event::Gone(Reason::AgentClosed);
    let agent_sent = by("9", Some(Waiting), M, gone(), Sender::Agent(agent()));
    assert_eq!((agent_sent.notify, agent_sent.rows.clone()), (true, vec!["9", "24"]));
    let system_sent = by("9", Some(Waiting), M, gone(), Sender::System);
    assert_eq!((system_sent.notify, system_sent.rows.clone()), (false, vec!["9"]));
    assert!(!to("21", Some(Taken), M, Event::Report(Report::Used { turn: 1 })).notify, "an effect tells nobody");
}

#[test]
fn row_25_later_evidence_of_done_ends_an_unknown() {
    assert_eq!(to("25", Some(Unknown), M, Event::Report(Report::Used { turn: 1 })).to, Some(Effect));
    assert_eq!(to("25", Some(Unknown), A, Event::Report(Report::Answered)).to, Some(Effect));
    let stopped = Event::Report(Report::TurnEnded { how: TurnEnd::Interrupted, by_this: true });
    assert_eq!(to("25", Some(Unknown), St, stopped).to, Some(Effect));
    assert!(step(Some(Unknown), M, &Event::Report(Report::Prompted { turn: 2 }), &user()).is_none(), "a late echo alone moves nothing");
}

#[test]
fn an_end_has_no_arrow_but_unknown_to_effect() {
    for from in [Effect, NoEffect, TakenBack, Moot] {
        for k in [M, A, St, C] {
            for e in events() {
                assert!(step(Some(from), k, &e, &user()).is_none_or(|c| c.to.is_none()), "{from:?} {k:?} {e:?}");
            }
        }
    }
}

/// One of each event, to probe every arrow.
fn events() -> Vec<Event> {
    let mut all = vec![
        Event::Written { role: false },
        Event::Written { role: true },
        Event::Arrive { void: false, object: Object::There(agent()) },
        Event::Arrive { void: false, object: Object::NoHolder },
        Event::Arrive { void: false, object: Object::Gone(vec![Reason::NoTarget]) },
        Event::Arrive { void: false, object: Object::Done },
        Event::Arrive { void: true, object: Object::There(agent()) },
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
        Event::NotKnowable,
        Event::Swept,
    ];
    for r in [
        Report::Prompted { turn: 1 },
        Report::Interrupted,
        Report::AlreadyEnded,
        Report::Answered,
        Report::Refused,
        Report::InDoubt,
        Report::Used { turn: 1 },
    ] {
        all.push(Event::Report(r));
    }
    for n in [NotWritten::Closed, NotWritten::HarnessGone, NotWritten::RequestEnded, NotWritten::CannotRead, NotWritten::InProgress] {
        all.push(Event::Report(Report::NotWritten(n)));
    }
    for how in [TurnEnd::Finished, TurnEnd::Interrupted, TurnEnd::Unknown] {
        for by_this in [false, true] {
            all.push(Event::Report(Report::TurnEnded { how, by_this }));
        }
    }
    for f in [File::NoMark, File::Marked, File::Unreadable] {
        all.push(Event::Dead(f));
    }
    for r in [vec![Report::Prompted { turn: 1 }], vec![Report::Prompted { turn: 1 }, Report::Used { turn: 1 }], vec![Report::Answered], vec![Report::Refused], vec![Report::Interrupted], vec![Report::NotWritten(NotWritten::HarnessGone)]] {
        all.push(Event::Dead(File::Proves(r)));
    }
    all
}

/// Every change the function gives, from every state and kind on every event, is one of
/// the rows of `ROWS` (from, kind and to as the row has them), and so is row 24 with it.
#[test]
fn no_transition_is_outside_the_table() {
    let froms = [None, Some(Unclaimed), Some(Waiting), Some(Handed), Some(Taken), Some(Effect), Some(NoEffect), Some(Unknown), Some(TakenBack), Some(Moot)];
    let mut used = std::collections::BTreeSet::new();
    for from in froms {
        for k in [M, A, St, C] {
            for e in events() {
                for s in [user(), Sender::System] {
                    let Some(c) = step(from, k, &e, &s) else { continue };
                    let row = ROWS.iter().find(|r| r.id == c.rows[0]).unwrap_or_else(|| panic!("row {} is not in ROWS", c.rows[0]));
                    assert!(row.from.contains(&from) && row.kinds.contains(&k) && row.to.contains(&c.to), "{from:?} {k:?} {e:?} gives {c:?}, outside row {}", row.id);
                    used.insert(c.rows[0]);
                    if c.notify {
                        assert_eq!(c.rows.get(1), Some(&"24"));
                        assert!(matches!(c.to, Some(NoEffect | Unknown | Moot)), "{c:?}");
                    }
                }
            }
        }
    }
    let all: std::collections::BTreeSet<&str> = ROWS.iter().map(|r| r.id).filter(|r| *r != "24").collect();
    assert_eq!(used, all, "every row but 24 (which goes with another) is reached");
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
        assert_eq!(sorted(d.kinds.clone()), sorted(row.kinds.to_vec()), "row {}: kinds", row.id);
        assert_eq!(sorted(d.to.clone()), sorted(row.to.to_vec()), "row {}: to", row.id);
        if row.id != "24" {
            assert_eq!(sorted(d.from.clone()), sorted(row.from.to_vec()), "row {}: from", row.id);
        }
    }
}
