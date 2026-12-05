//! Directed tests of the core (sidecar.md 4.4), driven one input at a time over a real file.

mod common;

use common::*;
use serde_json::json;
use workriver_sidecar::core::{EXIT_UNAUTHORIZED, Effect, Input, Retry};
use workriver_sidecar::file::{Evidence, Reader};
use workriver_sidecar::protocol::{CloseOutcome, Doubt, Done, FromDaemon, How, Live, Settled, ToDaemon, TurnHow, Unwritten, What};

fn writes_after_close(r: &Rig) -> usize {
    let close = r.effects.iter().position(|e| matches!(e, Effect::EndHarness { .. }) || matches!(e, Effect::Exit(_)));
    match close {
        Some(i) => r.effects[i..].iter().filter(|e| matches!(e, Effect::Write { .. })).count(),
        None => 0,
    }
}

#[test]
fn a_request_delivered_twice_has_one_effect() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    // Published again while its confirmation is awaited: nothing.
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    assert!(r.outcomes("prompt:m1/human").is_empty());
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 1 })]);
    // Published again after its outcome: the outcome again, from the record.
    r.clear();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m1/human"), 0);
    assert!(matches!(&r.sent[..], [ToDaemon::Outcome { again: true, how: How::Done(Done::Prompted { turn: 1 }), .. }, ToDaemon::Take { .. }]), "{:?}", r.sent);
}

#[test]
fn a_prompt_read_while_a_turn_runs_is_written_at_once_and_joins_it() {
    // The harness began a turn by itself between the `take` and the `ask` (decision 116):
    // the prompt is written all the same, never kept for later.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    // The same when `owed` gives it during a turn (5.3).
    r.owed(vec![prompt("prompt:m2/human", 1, "quick")]);
    assert_eq!(r.prompt_writes("prompt:m2/human"), 1);
    // Both are in the span the harness's turn opened.
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 1 })]);
    let rows = rows_of(&r, false);
    assert!(rows.iter().filter(|x| x.kind == "prompt").all(|x| x.turn == 1));
    assert_eq!(rows.iter().filter(|x| x.kind == "turn" && x.body["phase"] == "started").count(), 1);
}

#[test]
fn a_take_follows_each_change_of_the_situation() {
    let takes = |r: &Rig| -> Vec<(bool, Option<u32>, Vec<u64>)> {
        r.sent.iter().filter_map(|f| match f {
            ToDaemon::Take { free, turn, open } => Some((*free, *turn, open.clone())),
            _ => None,
        }).collect()
    };
    let mut r = Rig::new(1);
    // Not connected: none.
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    assert!(takes(&r).is_empty());
    // Bound: after `owed` and `events`, one; nothing before `events`.
    r.step(Input::Connected);
    r.owed(vec![]);
    assert!(takes(&r).is_empty());
    r.frame(FromDaemon::Events { after: 0 });
    assert_eq!(takes(&r), vec![(false, None, vec![])]);
    // The harness comes up.
    r.clear();
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1"}));
    assert_eq!(takes(&r), vec![(true, None, vec![])]);
    // `more`: one, though nothing changed.
    r.clear();
    r.frame(FromDaemon::More);
    assert_eq!(takes(&r), vec![(true, None, vec![])]);
    // A span begins; a request opens; it settles; the span ends.
    r.clear();
    r.harness(json!({"t": "started", "turn": "h1"}));
    assert_eq!(takes(&r), vec![(false, Some(1), vec![])]);
    r.clear();
    r.harness(json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept"]}));
    let seq = r.sent.iter().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).unwrap();
    assert_eq!(takes(&r), vec![(false, Some(1), vec![seq])]);
    r.clear();
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.harness(json!({"t": "resolved", "req": 1}));
    assert_eq!(takes(&r).last(), Some(&(true, None, vec![])));
    // After each `ask`, one. A prompt written and not yet answered begins a span that states
    // no turn: nothing in it can be stopped yet (decision 137).
    r.clear();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(takes(&r).last(), Some(&(false, None, vec![])));
    r.clear();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(takes(&r), vec![(false, None, vec![])]);
    // The prompt gets its outcome; the quota is used up, and comes back.
    r.clear();
    r.harness(json!({"t": "refused", "id": "prompt:m1/human", "error": "no"}));
    assert_eq!(takes(&r).last(), Some(&(true, None, vec![])));
    r.clear();
    r.harness(json!({"t": "quota"}));
    assert_eq!(takes(&r), vec![(false, None, vec![])]);
    r.clear();
    r.harness(json!({"t": "quota_back"}));
    assert_eq!(takes(&r), vec![(true, None, vec![])]);
    // Output alone changes nothing: no take.
    r.clear();
    r.harness(json!({"t": "say", "text": "x"}));
    assert!(takes(&r).is_empty());
    // Disconnected: none.
    r.step(Input::Disconnected);
    r.clear();
    r.harness(json!({"t": "started", "turn": "h2"}));
    assert!(takes(&r).is_empty());
}

#[test]
fn possibly_issued_is_committed_before_the_write() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    let commit = r.effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.actions.iter().any(|a| a.id == "prompt:m1/human" && a.state == workriver_sidecar::file::Step::PossiblyIssued))).unwrap();
    let write = r.effects.iter().position(|e| matches!(e, Effect::Write { action: Some(a), .. } if a == "prompt:m1/human")).unwrap();
    let accepted = r.effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.actions.iter().any(|a| a.id == "prompt:m1/human" && a.state == workriver_sidecar::file::Step::Accepted))).unwrap();
    assert!(accepted < commit && commit < write);
}

#[test]
fn a_stop_acts_when_read() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.clear();
    r.ask(stop("order:o1", 1, 1));
    // Written at once, in the middle of the turn.
    assert!(r.written.iter().any(|(v, a)| v["t"] == "stop" && v["turn"] == "h1" && a.as_deref() == Some("order:o1")));
    r.harness(json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(r.outcomes("order:o1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    match &r.turn_ends()[..] {
        [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Interrupted, stopped_by, .. }] => {
            assert_eq!(stopped_by.as_deref(), Some("order:o1"));
        }
        other => panic!("{other:?}"),
    }
    // A second stop of a span that ended: nothing written, already ended.
    r.clear();
    r.ask(stop("order:o2", 1, 1));
    assert!(r.written.is_empty());
    assert_eq!(r.outcomes("order:o2"), vec![How::Done(Done::AlreadyEnded)]);
}

#[test]
fn a_second_stop_of_a_span_writes_nothing_and_is_not_held() {
    // The keeper never hands it while the first is in progress (B5); given all the same, no
    // attempt is made and its object is not gone: "not written", which puts it back to wait
    // (B4). It is not kept here to wait for the first's outcome.
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(stop("order:o1", 1, 1));
    r.ask(stop("order:o2", 1, 1));
    assert_eq!(r.written.iter().filter(|(v, _)| v["t"] == "stop").count(), 1);
    assert_eq!(r.outcomes("order:o2"), vec![How::NotWritten(Unwritten::InProgress)]);
    r.harness(json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(r.outcomes("order:o1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
}

#[test]
fn a_stop_written_is_interrupted_whatever_ends_its_turn_and_the_end_says_by_whom() {
    // Decision 120: the interrupt went out and the turn ended another way. The outcome says
    // it was written; the turn's end, with no `stopped_by`, says it did not end the turn.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(stop("order:o1", 1, 1));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.outcomes("order:o1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { how: TurnHow::Finished, stopped_by: None, .. }]));
    // And a stop written when the harness dies is in doubt (decision 121).
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(stop("order:o1", 1, 1));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::ZERO });
    assert_eq!(r.outcomes("order:o1"), vec![How::InDoubt(Doubt::Gone)]);
}

#[test]
fn a_close_acts_when_read_mid_turn() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.clear();
    // The keeper gives the close first in its set (B6), and nothing is written after it.
    r.owed(vec![close(1), prompt("prompt:m1/human", 1, "hold"), prompt("prompt:m2/human", 1, "quick")]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone)]);
    assert_eq!(r.outcomes("prompt:m2/human"), vec![How::NotWritten(Unwritten::Closed)]);
    // The harness still talks while it ends: recorded, and nothing written to it.
    r.harness(json!({"t": "strange", "req": 9, "method": "x"}));
    // A close read first: not written, closed, whatever the kind (B2: its object is gone).
    r.ask(stop("order:o1", 1, 1));
    assert_eq!(r.outcomes("order:o1"), vec![How::NotWritten(Unwritten::Closed)]);
    assert!(r.written.is_empty());
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
    assert_eq!(r.exited, Some(0));
    assert_eq!(writes_after_close(&r), 0);
    assert_eq!(Reader::evidence_at(&r.path, 1, &close(1).action), Evidence::Closed(CloseOutcome::default()));
}

#[test]
fn a_close_in_the_first_owed_starts_no_harness() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(h)] if h.state.is_none() && h.session.is_none()));
    r.owed(vec![close(1), prompt("prompt:m1/human", 1, "quick")]);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    // No harness, and still one path: what this start's markers find is ended (6.1), and
    // `closed` waits for that end.
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert!(!rows_of(&r, false).iter().any(|x| x.kind == "closed"));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    // `closed` is written; the exit waits for `events`, so that it is also reported.
    assert_eq!(r.exited, None);
    r.frame(FromDaemon::Events { after: 0 });
    assert_eq!(r.exited, Some(0));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::NoMark(Some(Unwritten::Closed)));
    assert_eq!(Reader::evidence_at(&r.path, 1, &close(1).action), Evidence::Closed(CloseOutcome::default()));
}

#[test]
fn the_harness_starts_only_after_the_first_owed() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    r.owed(vec![]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    r.frame(FromDaemon::Events { after: 0 });
    // A prompt given before the harness is up is not written, and not held (decision 116).
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::NotWritten(Unwritten::HarnessGone)]);
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
    assert_eq!(r.prompt_writes("prompt:m1/human"), 0);
    r.ask(prompt("prompt:m2/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m2/human"), 1);
    // The first state after "up" carries the session, the model and the version.
    let first = r.sent.iter().find(|f| matches!(f, ToDaemon::State { .. })).unwrap();
    assert!(matches!(first, ToDaemon::State { state: Live::Idle, session: Some(_), runs_model: Some(_), runs_version: Some(_), .. }));
}

#[test]
fn an_error_reply_to_a_prompt_is_refused_at_once() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "refuse")]);
    r.harness(json!({"t": "refused", "id": "prompt:m1/human", "error": "busy"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Refused]);
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::Done(How::Refused));
    let ends = r.turn_ends();
    assert!(matches!(&ends[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Finished, .. }]), "{ends:?}");
    let outcome = r.sent.iter().position(|f| matches!(f, ToDaemon::Outcome { .. })).unwrap();
    let end = r.sent.iter().position(|f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    assert!(outcome < end);
    // A refusal does not block the next prompt.
    r.ask(prompt("prompt:m2/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m2/human"), 1);
}

fn last_take(r: &Rig) -> Option<(bool, Option<u32>)> {
    r.sent.iter().rev().find_map(|f| match f {
        ToDaemon::Take { free, turn, .. } => Some((*free, *turn)),
        _ => None,
    })
}

#[test]
fn a_stop_given_before_the_harness_named_its_turn_is_handed_once_it_does() {
    // E3a in the core (decision 137; sidecar.md 4.4, 4.5): the `take` states the turn only
    // while a harness turn the harness has named runs. The span begins at the write all the
    // same: the agent is working and not free.
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    r.owed(vec![prompt("prompt:m1/human", 1, "late")]);
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    assert_eq!(last_take(&r), Some((false, None)));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::State { state: Live::Working, .. })), "{:?}", r.sent);
    // The harness names its turn: the situation changed, and the `take` says so.
    r.clear();
    r.harness(json!({"t": "started", "turn": "h1"}));
    assert_eq!(last_take(&r), Some((false, Some(1))));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 1 })]);
    r.ask(stop("order:o1", 1, 1));
    assert_eq!(r.written.iter().filter(|(v, a)| v["t"] == "stop" && v["turn"] == "h1" && a.as_deref() == Some("order:o1")).count(), 1);
    r.harness(json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(r.outcomes("order:o1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Interrupted, stopped_by: Some(s), .. }] if s == "order:o1"), "{:?}", r.turn_ends());
    assert_eq!(last_take(&r), Some((true, None)));
}

#[test]
fn a_stop_read_with_no_named_harness_turn_in_the_span_is_nothing_to_stop() {
    // E3c (sidecar.md 4.4's table): a keeper that handed what did not fit. A prompt written
    // and not answered: nothing is written, no span ends, the prompt is not settled by it.
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "silent")]);
    r.clear();
    r.ask(stop("order:o1", 1, 1));
    assert!(r.written.is_empty(), "{:?}", r.written);
    assert_eq!(r.outcomes("order:o1"), vec![How::NotWritten(Unwritten::NothingToStop)]);
    assert!(r.outcomes("prompt:m1/human").is_empty());
    assert!(r.turn_ends().is_empty(), "{:?}", r.turn_ends());
    assert_eq!(last_take(&r), Some((false, None)));
    // The harness turn ended and a request keeps the span open: the same.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept"]}));
    assert_eq!(last_take(&r).map(|t| t.1), Some(Some(1)));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.turn_ends().is_empty());
    assert_eq!(last_take(&r).map(|t| t.1), Some(None));
    r.clear();
    r.ask(stop("order:o1", 1, 1));
    assert!(r.written.is_empty(), "{:?}", r.written);
    assert_eq!(r.outcomes("order:o1"), vec![How::NotWritten(Unwritten::NothingToStop)]);
    assert!(r.turn_ends().is_empty(), "{:?}", r.turn_ends());
    // `already_ended` is for a turn that is not the running span, and only for it.
    r.ask(stop("order:o2", 1, 2));
    assert_eq!(r.outcomes("order:o2"), vec![How::Done(Done::AlreadyEnded)]);
}

#[test]
fn the_reply_nothing_to_interrupt_leaves_an_unconfirmed_prompt_alone() {
    // E3c: the reply proves the interrupt's write and says nothing of a prompt (5.2).
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(prompt("prompt:m1/human", 1, "silent"));
    r.ask(stop("order:o1", 1, 1));
    assert_eq!(r.written.iter().filter(|(v, _)| v["t"] == "stop").count(), 1);
    r.harness(json!({"t": "nothing", "turn": "h1"}));
    assert_eq!(r.outcomes("order:o1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
    assert!(r.outcomes("prompt:m1/human").is_empty());
    // Its harness turn ends; the prompt keeps the span open, and stays in progress.
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.outcomes("prompt:m1/human").is_empty());
    assert!(r.turn_ends().is_empty(), "{:?}", r.turn_ends());
}

#[test]
fn a_late_confirmation_opens_the_span_of_the_turn_it_names() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "silent")]);
    // In doubt by a close (no stop settles a prompt, decision 137); the harness is being
    // ended and what it still says is read.
    r.ask(close(1));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone)]);
    r.clear();
    // The confirmation comes as the first word of a harness turn, with no span open.
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 2 })]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 2, .. }]));
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::Echo { turn: 2 });
}

#[test]
fn a_late_confirmation_of_an_ended_span_is_its_outcome_alone() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "silent")]);
    // The harness's turn runs and ends with no echo read: the prompt keeps the span open.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.turn_ends().is_empty());
    // A stop settles no prompt (decision 137): it is not written, and the span goes on.
    r.ask(stop("order:o1", 1, 1));
    assert_eq!(r.outcomes("order:o1"), vec![How::NotWritten(Unwritten::NothingToStop)]);
    assert!(r.turn_ends().is_empty());
    // A close puts it in doubt, and the span ends.
    r.ask(close(1));
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, .. }]));
    r.clear();
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 1 })]);
    // The turn's end was reported once; the echo names its turn, which is all the keeper
    // joins them by (B3). Nothing waits for output of an ended span.
    assert!(r.turn_ends().is_empty(), "{:?}", r.turn_ends());
}

#[test]
fn a_prompt_that_joins_a_turn_the_harness_started_is_confirmed_in_that_span() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    // The harness had started a turn by itself just before the write (5.3).
    r.harness(json!({"t": "started", "turn": "h7"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h7"}));
    r.harness(json!({"t": "ended", "turn": "h7", "how": "completed"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::Done(Done::Prompted { turn: 1 })]);
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, .. }]));
}

#[test]
fn an_unknown_what_ends_cannot_read() {
    let mut r = Rig::new(1);
    r.up();
    let text = json!({"jsonrpc": "2.0", "method": "owed", "params": {"requests": [{"action": "order:x", "generation": 1, "what": {"rewind": {"to": 3}}}]}}).to_string();
    let FromDaemon::Owed { requests } = (match FromDaemon::decode(&text) {
        workriver_sidecar::protocol::Decoded::Known(f) => f,
        other => panic!("{other:?}"),
    }) else {
        panic!()
    };
    assert!(matches!(requests[0].what, What::Unsupported(_)));
    r.owed(requests);
    assert_eq!(r.outcomes("order:x"), vec![How::NotWritten(Unwritten::CannotRead)]);
    assert_eq!(Reader::evidence_at(&r.path, 1, "order:x"), Evidence::NoMark(Some(Unwritten::CannotRead)));
    // A known `what` whose content it cannot read: an answer of a shape it does not know.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "request", "req": 5, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = r.sent.iter().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).unwrap();
    r.ask(workriver_sidecar::protocol::Request { action: "order:y".into(), generation: 1, what: What::Answer { request: seq, answer: json!({"freeform": "yes"}) } });
    assert_eq!(r.outcomes("order:y"), vec![How::NotWritten(Unwritten::CannotRead)]);
}

#[test]
fn a_new_generation_sends_no_row_of_an_earlier_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    // Generation 1: up, a prompt, its harness dies (`stopped`); then a file of a
    // generation that closed (`closed`).
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
        r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Stopped { .. })));
    }
    {
        let mut r = Rig::on(&path, 2);
        r.step(Input::Connected);
        r.owed(vec![close(2)]);
        r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
        r.frame(FromDaemon::Events { after: 0 });
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Closed { .. })));
    }
    let head = Reader::open(&path).unwrap().head().unwrap();
    let file = Reader::open(&path).unwrap().file().unwrap();
    let mut r = Rig::on(&path, 3);
    r.step(Input::Connected);
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(h)] if h.head == head && h.file == file && !file.is_empty()), "the hello names the file its seqs are of");
    r.owed(vec![]);
    // The daemon's position for a new generation is 0 whatever the file holds.
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1"}));
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Closed { .. } | ToDaemon::Stopped { .. })), "{:?}", r.sent);
    assert!(r.sent.iter().filter_map(ToDaemon::seq).all(|s| s > head));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::State { .. })));
}

#[test]
fn nothing_but_hello_is_sent_before_events_and_the_replay_is_a_suffix() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    let all: Vec<u64> = r.sent.iter().filter_map(ToDaemon::seq).collect();
    r.step(Input::Disconnected);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.clear();
    r.step(Input::Connected);
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    // `owed` gave the outcome again; it waits for `events`.
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(_)]), "{:?}", r.sent);
    let after = all[1];
    r.frame(FromDaemon::Events { after });
    let replay: Vec<u64> = r.sent.iter().filter(|f| !matches!(f, ToDaemon::Outcome { again: true, .. })).filter_map(ToDaemon::seq).collect();
    assert!(replay.windows(2).all(|w| w[0] < w[1]));
    assert!(replay.iter().all(|s| *s > after));
    assert!(replay.contains(&all[2]));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::TurnEnded { .. })));
    // The outcome given again is at or below the cursor; above it, the replay brings it.
    for f in &r.sent {
        if let ToDaemon::Outcome { again: true, seq, .. } = f {
            assert!(*seq <= after);
        }
    }
}

#[test]
fn an_owed_withdraws_nothing_and_acts_on_what_it_has_no_row_for() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.clear();
    // A set without it takes nothing back.
    r.owed(vec![]);
    assert!(r.outcomes("prompt:m1/human").is_empty());
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::Marked);
    // One it has no row for is an `ask` that was lost: acted on.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.owed(vec![stop("order:s1", 1, 1)]);
    assert!(r.written.iter().any(|(v, a)| v["t"] == "stop" && a.as_deref() == Some("order:s1")));
}

#[test]
fn refused_then_close_closes_at_once() {
    for then in [Some("close"), None, Some("later")] {
        let mut r = Rig::new(1);
        r.up();
        r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
        r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: then.map(str::to_owned) });
        assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })), "{then:?}");
        r.step(Input::Disconnected);
        assert!(r.effects.iter().any(|e| matches!(e, Effect::Reconnect(Retry::Never))));
        r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
        assert_eq!(r.exited, Some(0));
        let rd = Reader::open(&r.path).unwrap();
        assert!(rd.page(workriver_sidecar::file::Page::End, 10).unwrap().iter().any(|i| i.row().is_some_and(|row| row.kind == "closed")));
    }
}

#[test]
fn refused_then_after_turn_closes_when_nothing_is_under_way() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "slow")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
    r.step(Input::Disconnected);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    // Goes on without a daemon: records everything, takes nothing.
    r.clear();
    r.harness(json!({"t": "say", "text": "working"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Take { .. })));

    // A request that opens while it waits: it closes at once.
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "slow")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.harness(json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept"]}));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));

    // Nothing under way when refused: at once.
    let mut r = Rig::new(1);
    r.up();
    r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
}

#[test]
fn refused_then_stay_changes_nothing_and_tries_again_slowly() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.clear();
    r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: Some("stay".into()) });
    r.step(Input::Disconnected);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. } | Effect::Exit(_))));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Reconnect(Retry::Slowly))));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. } | Effect::Exit(_))));
}

#[test]
fn an_unauthorized_sidecar_with_no_harness_exits_and_one_with_a_harness_stays() {
    let mut r = Rig::new(1);
    r.step(Input::Unauthorized);
    assert_eq!(r.exited, Some(EXIT_UNAUTHORIZED));
    let mut r = Rig::new(1);
    r.up();
    r.step(Input::Unauthorized);
    assert_eq!(r.exited, None);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Reconnect(Retry::Slowly))));
}

#[test]
fn a_request_of_a_kind_the_adapter_does_not_know_is_refused_at_once() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.clear();
    r.harness(json!({"t": "strange", "req": 3, "method": "item/tool/call"}));
    assert!(r.written.iter().any(|(v, _)| v["t"] == "error" && v["req"] == 3));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Notice { .. })));
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::State { state: Live::Blocked, .. } | ToDaemon::PendingAdded(_))));
}

#[test]
fn when_the_harness_dies_every_request_gets_its_outcome_then_stopped() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "silent")]);
    r.harness(json!({"t": "request", "req": 1, "kind": "command", "options": ["accept"]}));
    let seq = r.sent.iter().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).unwrap();
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.ask(prompt("prompt:m2/human", 1, "quick"));
    r.step(Input::Ended { reason: Some("the harness exited with status 1".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone)]);
    assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::Gone)]);
    // Read while m1 was out, it was written into the same span (decision 116).
    assert_eq!(r.outcomes("prompt:m2/human"), vec![How::InDoubt(Doubt::Gone)]);
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Gone, .. })));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(_), .. })));
    assert_eq!(r.exited, Some(0));
}

#[test]
fn a_harness_that_fails_before_up_is_ended_and_stopped() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "fail", "reason": "no thread"}));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(s), .. }) if s == "no thread"));
}

#[test]
fn quota_comes_before_the_turn_end_and_the_take_is_not_free_until_it_is_back() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.clear();
    r.harness(json!({"t": "quota", "until": "2026-12-01T05:00:00Z"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    let q = r.sent.iter().position(|f| matches!(f, ToDaemon::Quota { .. })).unwrap();
    let e = r.sent.iter().position(|f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    assert!(q < e);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::State { state: Live::Idle, .. })));
    assert!(matches!(r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Take { .. })), Some(ToDaemon::Take { free: false, turn: None, .. })));
    // `hello` says it while it holds.
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.quota.is_some()));
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.clear();
    r.harness(json!({"t": "quota_back"}));
    assert!(matches!(r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Take { .. })), Some(ToDaemon::Take { free: true, .. })));
    // A prompt read while the quota is used up is written all the same (decision 116).
    r.harness(json!({"t": "quota"}));
    r.ask(prompt("prompt:m2/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m2/human"), 1);
}

#[test]
fn head_is_sent_at_most_once_per_period_after_the_file_grew() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "say", "text": "a"}));
    r.harness(json!({"t": "say", "text": "b"}));
    assert!(r.effects.iter().filter(|e| matches!(e, Effect::SetTimer(workriver_sidecar::core::Timer::Flush, _))).count() >= 1);
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    r.clear();
    r.step(Input::Timer(workriver_sidecar::core::Timer::Head));
    assert!(matches!(&r.sent[..], [ToDaemon::Head { .. }]));
    r.clear();
    r.step(Input::Timer(workriver_sidecar::core::Timer::Head));
    assert!(r.sent.is_empty());
}

#[test]
fn a_close_by_hand_reports_closed() {
    let mut r = Rig::new(1);
    r.up();
    r.step(Input::Signal);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
}

#[test]
fn a_request_of_another_generation_is_dropped() {
    let mut r = Rig::new(2);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    assert_eq!(r.prompt_writes("prompt:m1/human"), 0);
    assert_eq!(Reader::evidence_at(&r.path, 2, "prompt:m1/human"), Evidence::NoMark(None));
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::NoMark(None));
}

#[test]
fn a_kind_the_core_does_not_know_and_a_form_pass_through_whole() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let form = json!({"title": "Which branch?", "fields": [{"name": "branch", "type": "string", "x-later": {"anything": [1, 2]}}]});
    r.harness(json!({"t": "request", "req": 4, "turn": "h1", "kind": "question", "form": form}));
    let added = r.sent.iter().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.clone()), _ => None }).unwrap();
    assert_eq!(added.pending.kind, "question");
    assert_eq!(added.pending.form.as_ref(), Some(&form));
    assert!(added.pending.options.is_none());
    // The answer is handed to the adapter whole, unparsed.
    let given = json!({"form": {"branch": "main", "x-later": [true]}, "extra": 1});
    r.ask(workriver_sidecar::protocol::Request { action: "order:f1".into(), generation: 1, what: What::Answer { request: added.seq, answer: given.clone() } });
    assert!(r.written.iter().any(|(v, a)| v["t"] == "answer" && v["payload"] == given && a.as_deref() == Some("order:f1")), "{:?}", r.written);
    // And `hello` carries the open request the same way.
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.pending.len() == 1 && h.pending[0].kind == "question" && h.pending[0].form.as_ref() == Some(&form)));
}

// ---- the fix round after the review of the first build ---------------------------------

fn rows_of(r: &Rig, raw: bool) -> Vec<workriver_sidecar::file::Row> {
    let rd = Reader::open(&r.path).unwrap();
    rd.read(&workriver_sidecar::file::Read { raw, ..workriver_sidecar::file::Read::page(workriver_sidecar::file::Page::After(0), 500) })
        .unwrap()
        .into_iter()
        .map(|i| i.row().unwrap().clone())
        .collect()
}

#[test]
fn a_reply_to_an_older_interrupt_settles_no_later_stop() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.ask(stop("order:s1", 1, 1));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.ask(prompt("prompt:m2/human", 1, "hold"));
    r.harness(json!({"t": "started", "turn": "h2"}));
    r.ask(stop("order:s2", 1, 2));
    // The reply to the first interrupt comes late.
    r.harness(json!({"t": "interrupted", "turn": "h1"}));
    r.harness(json!({"t": "nothing", "turn": "h1"}));
    assert!(r.outcomes("order:s2").is_empty(), "{:?}", r.outcomes("order:s2"));
    assert!(r.outcomes("prompt:m2/human").is_empty(), "a stale reply cleared the prompt");
    r.harness(json!({"t": "interrupted", "turn": "h2"}));
    assert_eq!(r.outcomes("order:s2"), vec![How::Done(Done::Interrupted { turn: 2 })]);
}

#[test]
fn a_sidecar_refused_with_stay_takes_nothing_until_a_compatible_daemon_binds() {
    let mut r = Rig::new(1);
    r.up();
    r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: Some("stay".into()) });
    r.step(Input::Disconnected);
    r.clear();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.step(Input::Connected);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Take { .. })));
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Take { free: true, .. })), "{:?}", r.sent.last());
}

#[test]
fn a_request_that_comes_during_a_close_is_settled_before_closed() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(close(1));
    r.harness(json!({"t": "request", "req": 7, "kind": "command", "options": ["accept"]}));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    let added = r.sent.iter().position(|f| matches!(f, ToDaemon::PendingAdded(_))).unwrap();
    let settled = r.sent.iter().position(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Gone, .. })).unwrap();
    let closed = r.sent.iter().position(|f| matches!(f, ToDaemon::Closed { .. })).unwrap();
    assert!(added < settled && settled < closed);
    assert!(r.written.is_empty() || !r.written.iter().any(|(v, _)| v["t"] == "answer"));
}

#[test]
fn output_alone_waits_for_the_flush_timer() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    for _ in 0..100 {
        r.step(Input::Stderr("x".into()));
        r.harness(json!({"t": "say", "text": "y"}));
    }
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::Commit(_))), "output committed line by line");
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::Commit(_))).count(), 1);
    // A row that has a notice is committed at once, with the output before it.
    r.harness(json!({"t": "say", "text": "z"}));
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    let last = r.effects.iter().rev().find_map(|e| match e { Effect::Commit(tx) => Some(tx.clone()), _ => None }).unwrap();
    assert!(last.rows.windows(2).all(|p| p[0].seq < p[1].seq));
}

#[test]
fn the_head_said_is_the_files_whatever_order_a_line_gives_its_rows() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "mixed"}));
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    let head = Reader::open(&r.path).unwrap().head().unwrap();
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.head == head), "{:?} vs {head}", r.sent.last());
}

#[test]
fn a_replay_advances_by_the_connections_window() {
    let mut r = Rig::new(1);
    r.up();
    for i in 0..300 {
        r.harness(json!({"t": "notice", "i": i}));
        r.harness(json!({"t": "compacted"}));
    }
    r.step(Input::Disconnected);
    r.drains = false;
    r.clear();
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    let first = r.sent.iter().filter(|f| f.seq().is_some()).count();
    assert!(first < workriver_sidecar::core::WINDOW && first > 0, "{first}");
    // A close is still read at once, behind no replay.
    r.ask(close(1));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    let mut more = 0;
    for _ in 0..10 {
        let before = r.sent.len();
        r.drain();
        more += r.sent.len() - before;
    }
    assert!(more > 0);
}

#[test]
fn the_quota_coming_back_while_idle_says_idle_again() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "quota", "until": "later"}));
    r.clear();
    r.harness(json!({"t": "quota_back"}));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::State { state: Live::Idle, .. })), "{:?}", r.sent);
}

#[test]
fn an_answer_to_a_request_that_ended_ends_request_ended_whatever_its_shape() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "request", "req": 4, "kind": "question", "form": {"questions": []}}));
    let seq = r.sent.iter().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).unwrap();
    r.harness(json!({"t": "resolved", "req": 4}));
    r.ask(workriver_sidecar::protocol::Request { action: "order:f1".into(), generation: 1, what: What::Answer { request: seq, answer: json!({"q1": ["main"]}) } });
    assert_eq!(r.outcomes("order:f1"), vec![How::NotWritten(Unwritten::RequestEnded)]);
}

#[test]
fn a_broken_input_ends_the_harness_and_settles_what_was_written() {
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "silent")]);
    r.step(Input::InputBroken { reason: "EPIPE".into() });
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone)]);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(s), .. }) if s.contains("input")));
}

#[test]
fn every_frame_is_kept_once_beside_the_rows_it_gives() {
    let mut r = Rig::new(1);
    r.up();
    let lines = [
        json!({"t": "say", "text": "a"}),
        json!({"t": "mixed"}),
        json!({"t": "unheard-of", "x": 1}),
        json!({"t": "started", "turn": "h1"}),
        json!({"t": "ended", "turn": "h1", "how": "completed"}),
    ];
    for l in &lines {
        r.harness(l.clone());
    }
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    let all = rows_of(&r, true);
    let raws: Vec<String> = all.iter().filter_map(|x| x.raw.clone()).map(|b| String::from_utf8(b).unwrap()).collect();
    // `up` first, then each line once, in order, as it came.
    assert_eq!(raws.len(), lines.len() + 1);
    for (got, want) in raws[1..].iter().zip(&lines) {
        assert_eq!(got, &want.to_string());
    }
    // The line that gave two rows is in the first of them; `ended` gave a turn's end and a
    // state: the first holds it.
    let mixed = all.iter().position(|x| x.raw.as_deref() == Some(lines[1].to_string().as_bytes())).unwrap();
    assert_eq!(all[mixed].kind, "compacted");
    assert!(all[mixed + 1].raw.is_none());
    // A frame the adapter made no event of: a `frame` row with an empty body. The started
    // turn gave a `turn` row (its frame), the derived state none.
    assert!(all.iter().any(|x| x.kind == "turn" && x.raw.is_some()));
    assert!(all.iter().filter(|x| x.kind == "state").skip(1).all(|x| x.raw.is_none()));
    let plain = rows_of(&r, false);
    assert!(plain.iter().all(|x| x.kind != "frame" && x.raw.is_none()));
    // A line that produced only a frame is in a `frame` row.
    r.harness(json!({"t": "nothing", "turn": "none"}));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    let last = rows_of(&r, true).into_iter().last().unwrap();
    assert_eq!((last.kind.as_str(), &last.body), ("frame", &json!({})));
}

#[test]
fn a_tool_row_keeps_fields_it_does_not_read() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "tool", "item": "c1", "phase": "started", "title": "ls", "pid": 4242}));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    let tool = rows_of(&r, false).into_iter().find(|x| x.kind == "tool").unwrap();
    assert_eq!(tool.body["pid"], 4242);
    // No frame is sent for it.
    assert!(!r.sent.iter().any(|f| f.encode().contains("4242")));
}

#[test]
fn a_damaged_close_row_gives_no_clean_close() {
    let damaged = workriver_sidecar::file::Row { seq: 9, generation: 1, turn: 0, kind: "closed".into(), at: "t".into(), body: json!({"outcome": {"alive": "x"}}), raw: None };
    assert_eq!(workriver_sidecar::notice::notice_of(&damaged), None);
    // A close writes its three lists: an outcome that lacks them is damaged, not clean.
    for outcome in [json!({}), json!({"unknown": 1}), json!({"ended": [], "alive": []})] {
        let missing = workriver_sidecar::file::Row { body: json!({"outcome": outcome}), ..damaged.clone() };
        assert_eq!(workriver_sidecar::notice::notice_of(&missing), None, "{outcome}");
    }
    let whole = workriver_sidecar::file::Row { body: json!({"outcome": {"ended": [], "alive": [], "unverifiable": []}}), ..damaged };
    assert!(matches!(workriver_sidecar::notice::notice_of(&whole), Some(ToDaemon::Closed { .. })));
}

#[test]
fn a_delta_keeps_its_text_and_no_frame_and_any_other_line_its_bytes() {
    let mut r = Rig::new(1);
    r.up();
    let delta = json!({"t": "delta", "text": "piece"});
    r.harness(delta.clone());
    // A line that is not UTF-8, and gives no event of its own kind: kept as it came.
    let odd: Vec<u8> = vec![b'{', 0xff, 0xfe, b'x', b'}'];
    r.step(Input::Line(odd.clone()));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    let all = rows_of(&r, true);
    let d = all.iter().find(|x| x.kind == "delta").unwrap();
    assert_eq!((d.body["text"].as_str(), &d.raw), (Some("piece"), &None));
    assert!(!all.iter().any(|x| x.raw.as_deref() == Some(delta.to_string().as_bytes())), "a delta's line is in a raw");
    assert_eq!(all.iter().filter(|x| x.raw.as_deref() == Some(&odd[..])).count(), 1, "the odd line, byte for byte");
    assert!(workriver_sidecar::core::keeps_raw("message") && !workriver_sidecar::core::keeps_raw("delta"));
}

#[test]
fn a_close_fences_the_harness_before_anything_of_it_is_committed() {
    for by in ["daemon", "hand", "refusal"] {
        let mut r = Rig::new(1);
        r.up();
        r.owed(vec![prompt("prompt:m1/human", 1, &"b".repeat(100_000))]);
        r.clear();
        match by {
            "daemon" => {
                r.ask(close(1));
            }
            "hand" => {
                r.step(Input::Signal);
            }
            _ => {
                r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: None });
            }
        }
        let fence = r.effects.iter().position(|e| matches!(e, Effect::Fence)).unwrap_or_else(|| panic!("{by}: no fence: {:?}", r.effects));
        let commit = r.effects.iter().position(|e| matches!(e, Effect::Commit(_))).expect("a commit");
        let end = r.effects.iter().position(|e| matches!(e, Effect::EndHarness { .. })).expect("the end");
        assert!(fence < commit && commit < end, "{by}: {:?}", r.effects);
        assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::Fence)).count(), 1, "{by}");
    }
}

/// A new connection after `n` notices, replayed from the start: it takes nothing until it is
/// told to.
fn replay_of(n: usize) -> Rig {
    let mut r = Rig::new(1);
    r.up();
    for _ in 0..n {
        r.harness(json!({"t": "compacted"}));
    }
    r.drains = false;
    r.step(Input::Disconnected);
    r.clear();
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r
}

#[test]
fn an_exit_waits_until_the_connection_took_every_notice_up_to_closed() {
    let mut r = replay_of(300);
    r.ask(close(1));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(4) });
    assert_eq!(r.exited, None, "it exited with notices not yet carried");
    for _ in 0..10 {
        if r.exited.is_some() {
            break;
        }
        r.drain();
    }
    assert_eq!(r.exited, Some(0));
    let seqs: Vec<u64> = r.sent.iter().filter_map(ToDaemon::seq).collect();
    let head = Reader::open(&r.path).unwrap().head().unwrap();
    assert!(seqs.windows(2).all(|p| p[0] < p[1]) && seqs.last() == Some(&head), "{seqs:?}");
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })), "{:?}", r.sent.last());
    let exit = r.effects.iter().position(|e| matches!(e, Effect::Exit(_))).unwrap();
    let last_send = r.effects.iter().rposition(|e| matches!(e, Effect::Send(_))).unwrap();
    assert!(last_send < exit);

    // With nothing left of the forced end's time it exits at once; the daemon reads the file.
    let mut r = replay_of(300);
    r.ask(close(1));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::ZERO });
    assert_eq!(r.exited, Some(0));
}

#[test]
fn replies_count_toward_the_window_and_an_outcome_given_again_waits_for_the_cursor() {
    let mut r = Rig::new(1);
    r.up();
    for _ in 0..300 {
        r.harness(json!({"t": "compacted"}));
    }
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.drains = false;
    r.step(Input::Disconnected);
    r.clear();
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    // The replay is far below the outcome: published again, nothing is given again.
    for _ in 0..300 {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
    }
    let handed = r.sent.len();
    assert!(handed <= workriver_sidecar::core::WINDOW, "{handed} frames before the connection took any");
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Outcome { again: true, .. })));
    for _ in 0..5 {
        r.drain();
    }
    // The replay brought the outcome in its turn, once.
    let outcomes: Vec<_> = r.sent.iter().filter(|f| matches!(f, ToDaemon::Outcome { action, .. } if action == "prompt:m1/human")).collect();
    assert!(matches!(&outcomes[..], [ToDaemon::Outcome { again: false, .. }]), "{outcomes:?}");
    // Now below the cursor: given again, and no more than the window holds before it is taken.
    r.clear();
    for _ in 0..300 {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
    }
    // A `take` follows each `ask`, in the same window.
    assert!(r.sent.len() <= workriver_sidecar::core::WINDOW && r.sent.iter().all(|f| matches!(f, ToDaemon::Outcome { again: true, .. } | ToDaemon::Take { .. })), "{}", r.sent.len());
}

#[test]
fn an_earlier_turns_end_settles_no_stop_of_a_later_turn_in_the_span() {
    let mut r = Rig::new(1);
    r.up();
    // A request of h1 keeps the span open after h1 ends; h2 starts in it and is stopped.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.harness(json!({"t": "started", "turn": "h2"}));
    r.ask(stop("order:s1", 1, 1));
    assert!(r.written.iter().any(|(v, _)| v["t"] == "stop" && v["turn"] == "h2"));
    // h1's end said again: h2 still runs, the stop waits.
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.outcomes("order:s1").is_empty(), "{:?}", r.outcomes("order:s1"));
    r.harness(json!({"t": "interrupted", "turn": "h2"}));
    assert_eq!(r.outcomes("order:s1"), vec![How::Done(Done::Interrupted { turn: 1 })]);
}

#[test]
fn joined_delta_pieces_keep_no_frame_and_the_line_that_gives_them_out_keeps_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = Rig::with(&dir.path().join("output.sqlite"), 1, fake::Fake::joining());
    r.up();
    let say = json!({"t": "say", "text": "done"});
    for piece in ["a", "b", "c"] {
        r.harness(json!({"t": "delta", "text": piece}));
    }
    r.harness(say.clone());
    r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
    let rows = rows_of(&r, true);
    let raws: Vec<Vec<u8>> = rows.iter().filter_map(|x| x.raw.clone()).collect();
    let up = json!({"t": "up", "session": "s1", "model": "m", "version": "v"});
    assert_eq!(raws, vec![up.to_string().into_bytes(), say.to_string().into_bytes()]);
    let deltas: Vec<&str> = rows.iter().filter(|x| x.kind == "delta").map(|x| x.body["text"].as_str().unwrap()).collect();
    assert_eq!(deltas, vec!["ab", "c"]);
}

#[test]
fn a_group_that_could_not_be_listed_is_said_so_beside_the_close() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(close(1));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: true, left: std::time::Duration::from_secs(4) });
    let rows = rows_of(&r, false);
    let closed = rows.iter().position(|x| x.kind == "closed").unwrap();
    assert!(rows[..closed].iter().any(|x| x.kind == "notice" && x.body["show"] == true && x.body["level"] == "warning"), "{rows:?}");
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Notice { .. })));
}

#[test]
fn a_request_read_while_the_exit_waits_for_the_connection_gets_its_outcome() {
    let mut r = replay_of(300);
    // The harness dies; `stopped` is written and the exit waits for the connection.
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(4) });
    assert_eq!(r.exited, None);
    r.ask(prompt("prompt:m1/human", 1, "late"));
    r.ask(close(1));
    // The harness is reaped: the close's end looks for its markers only, and ends.
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(4) });
    let rd = Reader::open(&r.path).unwrap();
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::NoMark(Some(Unwritten::HarnessGone)));
    assert!(matches!(rd.evidence(1, "close:c1"), Evidence::Closed(_)), "{:?}", rd.evidence(1, "close:c1"));
}

#[test]
fn a_late_acknowledgment_releases_only_the_frames_it_names() {
    let mut r = replay_of(600);
    assert_eq!(r.handed, workriver_sidecar::core::WINDOW as u64);
    // A word for the first 100 frames only: 100 more are handed, the window never exceeded.
    r.step(Input::Drained { taken: 100 });
    assert_eq!(r.handed, 100 + workriver_sidecar::core::WINDOW as u64);
    r.ask(close(1));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(4) });
    for _ in 0..10 {
        if r.sent.iter().any(|f| matches!(f, ToDaemon::Closed { .. })) {
            break;
        }
        r.drain();
    }
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })), "{:?}", r.sent.last());
    // The writer's word for everything but `closed`, coming late: the sidecar does not exit.
    r.step(Input::Drained { taken: r.handed - 1 });
    assert_eq!(r.exited, None, "it exited before the connection sent closed");
    // A count above what was handed releases no more than was handed.
    r.step(Input::Drained { taken: r.handed + 50 });
    assert_eq!(r.exited, Some(0));
}

#[test]
fn a_piece_the_adapter_holds_is_given_out_at_the_flush_and_at_the_end() {
    for end in ["flush", "end"] {
        let dir = tempfile::tempdir().unwrap();
        let mut r = Rig::with(&dir.path().join("output.sqlite"), 1, fake::Fake::joining());
        r.up();
        // One piece, which a joining adapter holds for the next.
        r.harness(json!({"t": "delta", "text": "last piece"}));
        if end == "flush" {
            r.step(Input::Timer(workriver_sidecar::core::Timer::Flush));
        } else {
            r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::from_secs(4) });
        }
        let text: String = rows_of(&r, true).iter().filter(|x| x.kind == "delta").map(|x| x.body["text"].as_str().unwrap().to_owned()).collect();
        assert_eq!(text, "last piece", "{end}");
        assert!(rows_of(&r, true).iter().all(|x| x.kind != "delta" || x.raw.is_none()));
    }
}

#[test]
fn used_is_the_first_output_of_the_model_after_the_echo_once_per_prompt() {
    let used = |r: &Rig| -> Vec<(String, u32)> {
        r.sent.iter().filter_map(|f| match f {
            ToDaemon::Used { action, turn, .. } => Some((action.clone(), *turn)),
            _ => None,
        }).collect()
    };
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    // Output before the prompt joined the turn is not its.
    r.harness(json!({"t": "output", "turn": "h1", "text": "before"}));
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.harness(json!({"t": "output", "turn": "h1", "text": "between"}));
    assert!(used(&r).is_empty(), "output before the echo is no evidence");
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "after"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "more"}));
    assert_eq!(used(&r), vec![("prompt:m1/human".to_owned(), 1)]);
    // The row is in the file, in the transaction of the output that is its evidence.
    let rows = rows_of(&r, false);
    let u = rows.iter().find(|x| x.kind == "used").unwrap();
    assert_eq!(u.body["action"], "prompt:m1/human");
    let at = |seq: u64| r.effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.rows.iter().any(|x| x.seq == seq))).unwrap();
    let evidence = rows.iter().find(|x| x.kind == "message" && x.body["text"] == "after").unwrap();
    assert_eq!(at(u.seq), at(evidence.seq));
    // Output of another harness turn is not this prompt's either.
    let mut r = Rig::new(1);
    r.up();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.harness(json!({"t": "started", "turn": "h2"}));
    r.harness(json!({"t": "output", "turn": "h2", "text": "later"}));
    assert!(used(&r).is_empty());
}

#[test]
fn a_late_echo_after_in_doubt_is_sent_and_a_used_after_it_too() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(prompt("prompt:m1/human", 1, "silent"));
    r.ask(close(1));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone)]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    assert_eq!(r.outcomes("prompt:m1/human"), vec![How::InDoubt(Doubt::Gone), How::Done(Done::Prompted { turn: 2 })]);
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Used { action, turn: 2, .. } if action == "prompt:m1/human")));
}

#[test]
fn hello_states_what_this_binary_carries() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    let Some(ToDaemon::Hello(h)) = r.sent.first() else { panic!() };
    assert_eq!(h.carries.what, vec!["prompt", "stop", "answer", "close"]);
    assert_eq!(h.carries.answers, vec!["option", "form"]);
}

#[test]
fn a_harness_that_dies_mid_turn_ends_the_span_unknown() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::ZERO });
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Unknown, .. }]), "{:?}", r.turn_ends());
    let end = r.sent.iter().position(|f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    let stopped = r.sent.iter().position(|f| matches!(f, ToDaemon::Stopped { .. })).unwrap();
    assert!(end < stopped);
}

#[test]
fn a_request_an_earlier_generation_has_a_row_for_is_this_generations_to_write() {
    // An attempt and its record are of one generation (B4): what generation 1 read and did
    // not write is generation 2's to write, once; generation 1's row is left as it is.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    for (kind, setup) in [("not written", true), ("accepted only", false)] {
        let _ = std::fs::remove_file(&path);
        {
            let mut r = Rig::on(&path, 1);
            // Bound, its harness starting and not up.
            r.step(Input::Connected);
            r.owed(vec![]);
            r.frame(FromDaemon::Events { after: 0 });
            if setup {
                r.ask(prompt("prompt:m1/human", 1, "quick"));
                assert_eq!(r.outcomes("prompt:m1/human"), vec![How::NotWritten(Unwritten::HarnessGone)]);
            } else {
                let tx = workriver_sidecar::file::Tx {
                    rows: vec![],
                    actions: vec![workriver_sidecar::file::Action { id: "prompt:m1/human".into(), generation: 1, kind: "prompt".into(), target: Some(json!({"prompt": {"text": "quick"}})), state: workriver_sidecar::file::Step::Accepted, outcome: None, seq: None, at: "t".into() }],
                };
                r.writer.commit(&tx).unwrap();
            }
        }
        let mut r = Rig::on(&path, 2);
        r.up();
        r.ask(prompt("prompt:m1/human", 2, "quick"));
        assert_eq!(r.prompt_writes("prompt:m1/human"), 1, "{kind}: generation 2 writes it");
        // And only once: asked again, its own row answers.
        r.owed(vec![prompt("prompt:m1/human", 2, "quick")]);
        assert_eq!(r.prompt_writes("prompt:m1/human"), 1, "{kind}");
    }
}

#[test]
fn a_sidecar_that_is_not_bound_acts_on_no_request() {
    // sidecar.md 3.2: a refused sidecar has no binding. One condition admits a request, for
    // an `ask` and an `owed` alike.
    let mut r = Rig::new(1);
    r.up();
    r.frame(FromDaemon::Refused { reason: "older".into(), speaks: None, then: Some("stay".into()) });
    r.clear();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.ask(stop("order:s1", 1, 1));
    // An `owed` on the refused connection itself binds nothing either.
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    assert!(r.written.is_empty(), "{:?}", r.written);
    assert!(r.sent.is_empty(), "{:?}", r.sent);
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::NoMark(None));
    // A new binding is admitted by its `owed`, which is acted on like any request.
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
}

#[test]
fn the_sidecar_acts_on_an_owed_set_in_the_order_given() {
    // The sidecar does not order (B6: the keeper alone): a set is acted on as it came.
    let mut r = Rig::new(1);
    r.up();
    r.owed(vec![prompt("prompt:m1/human", 1, "quick"), close(1)]);
    let write = r.effects.iter().position(|e| matches!(e, Effect::Write { action: Some(a), .. } if a == "prompt:m1/human")).expect("the prompt was written");
    let fence = r.effects.iter().position(|e| matches!(e, Effect::Fence)).expect("the close fenced");
    assert!(write < fence);
}

#[test]
fn a_stop_is_not_written_when_its_object_cannot_be_reached() {
    // The same three reasons as for any kind: a close read first, the harness not up.
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.ask(stop("order:s1", 1, 1));
    assert_eq!(r.outcomes("order:s1"), vec![How::NotWritten(Unwritten::HarnessGone)]);
}

#[test]
fn a_connection_that_has_not_read_its_owed_acts_on_no_request() {
    // Admitted means bound, and a connection is bound when its own first `owed` was read,
    // not when its transport is up (sidecar.md 3.4): a request before it, of any kind and
    // however it came, is not acted on.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.clear();
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    r.ask(stop("order:s1", 1, 1));
    r.frame(FromDaemon::Events { after: 0 });
    assert!(r.written.is_empty(), "{:?}", r.written);
    assert!(r.sent.is_empty(), "{:?}", r.sent);
    assert_eq!(Reader::evidence_at(&r.path, 1, "prompt:m1/human"), Evidence::NoMark(None));
    // Its `owed` binds it: the same request is acted on then.
    r.owed(vec![stop("order:s1", 1, 1)]);
    r.frame(FromDaemon::Events { after: 0 });
    assert_eq!(r.outcomes("order:s1"), vec![]);
    assert!(!r.written.is_empty());
}


/// A sidecar started again on its generation's file after the
/// harness was reaped still closes by the second marker of the session its `launch` row
/// recorded; a generation that never launched has none.
#[test]
fn a_core_opened_again_keeps_the_recorded_session_for_its_close() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let mut rig = Rig::on(&path, 1);
    rig.up();
    let expected = rig.core.second_marker().expect("a session once it is up");
    drop(rig);
    assert_eq!(Rig::on(&path, 1).core.second_marker(), Some(expected));
    assert_eq!(Rig::on(&path, 2).core.second_marker(), None, "a generation that never launched");
}

// ---- the adapter's words about a request and its answer (sidecar.md 14.1.3, rule E) ----

/// The `seq` of the request the last `pending_added` reported.
fn opened(r: &Rig) -> u64 {
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).expect("a request opened")
}

/// The `settled` rows of request `seq`, in order.
fn settled_of(r: &Rig, seq: u64) -> Vec<Settled> {
    rows_of(r, false).into_iter().filter(|x| x.kind == "settled" && x.body["request"] == seq).map(|x| serde_json::from_value(x.body["how"].clone()).unwrap()).collect()
}

fn ended(r: &mut Rig) {
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::ZERO });
}

/// A request of harness id `req` in harness turn `h`; its `seq`.
fn asks(r: &mut Rig, req: u64, h: Option<&str>) -> u64 {
    r.harness(json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]}));
    opened(r)
}

fn last_state(r: &Rig) -> Option<Live> {
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::State { state, .. } => Some(*state), _ => None })
}

fn take_free(r: &Rig) -> Option<bool> {
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::Take { free, .. } => Some(*free), _ => None })
}

/// The answer line written for `action`.
fn answer_line(r: &Rig, action: &str) -> Option<serde_json::Value> {
    r.written.iter().find(|(v, a)| v["t"] == "answer" && a.as_deref() == Some(action)).map(|(v, _)| v.clone())
}

#[test]
fn k1_each_word_moves_its_own_record_in_each_condition() {
    // The request's table. `Resolved`, open, no answer written: settled withdrawn. The
    // harness's id (7) and the adapter's number (1) differ.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    // `Resolved`, settled: nothing (a second frame of that id names nothing).
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);

    // `Resolved`, an answer written: not settled here, and no outcome.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    assert_eq!(answer_line(&r, "order:a1").map(|v| (v["req"].clone(), v["instance"].clone())), Some((json!(7), json!(1))));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert!(settled_of(&r, seq).is_empty());
    assert!(r.outcomes("order:a1").is_empty());
    // The answer's table: `Proved`, an answer written and no outcome: done, settled answered.
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
    // Anything else: a settled request whose answer is done. Nothing.
    r.harness(json!({"t": "proved", "instance": 1}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);

    // `AnswerRefused`, an answer written: refused, settled withdrawn; then nothing moves it.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, None);
    r.ask(answer("order:a1", 1, seq, "decline"));
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Refused]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Refused]);

    // `Unproved`, an answer written: in doubt, settled withdrawn. Then `AnswerRefused` and
    // `Unproved` of the answer in doubt: nothing; `Proved`: done, nothing of the request.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "unproved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::NoEcho)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::NoEcho)]);
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::NoEcho), How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);

    // A word about an answer, of an open request with no answer written: nothing.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    for w in ["proved", "unproved", "answer_refused"] {
        r.harness(json!({"t": w, "instance": 1}));
    }
    assert!(settled_of(&r, seq).is_empty());
    assert!(r.sent.iter().all(|f| !matches!(f, ToDaemon::PendingSettled { .. })));

    // The harness's death: open with no answer, gone; open with an answer, gone and in doubt
    // (`gone`); an answer in doubt already: nothing more.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 8, Some("h1"));
    let c = asks(&mut r, 9, Some("h1"));
    r.ask(answer("order:b", 1, b, "accept"));
    r.ask(answer("order:c", 1, c, "accept"));
    r.harness(json!({"t": "resolved", "req": 9}));
    r.harness(json!({"t": "unproved", "instance": 3}));
    ended(&mut r);
    assert_eq!(settled_of(&r, a), vec![Settled::Gone]);
    assert_eq!(settled_of(&r, b), vec![Settled::Gone]);
    assert_eq!(r.outcomes("order:b"), vec![How::InDoubt(Doubt::Gone)]);
    assert_eq!(settled_of(&r, c), vec![Settled::Withdrawn]);
    assert_eq!(r.outcomes("order:c"), vec![How::InDoubt(Doubt::NoEcho)]);
}

#[test]
fn k2_history_1_each_input_moves_its_own_record() {
    for how in ["completed", "interrupted"] {
        let mut r = Rig::new(1);
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        let seq = asks(&mut r, 7, Some("h1"));
        r.ask(answer("order:a1", 1, seq, "decline"));
        // The end: the request open, the answer without outcome, the span open, blocked.
        r.clear();
        r.harness(json!({"t": "ended", "turn": "h1", "how": how}));
        assert!(r.outcomes("order:a1").is_empty(), "{how}");
        assert!(settled_of(&r, seq).is_empty(), "{how}");
        assert!(r.turn_ends().is_empty(), "{how}");
        assert_eq!(last_state(&r).or(Some(Live::Blocked)), Some(Live::Blocked), "{how}");
        // `resolved`: no settled row, no outcome; the last hold is released: the span ends
        // here, idle, free.
        r.clear();
        r.harness(json!({"t": "resolved", "req": 7}));
        assert!(settled_of(&r, seq).is_empty(), "{how}");
        assert!(r.outcomes("order:a1").is_empty(), "{how}");
        assert_eq!(r.turn_ends().len(), 1, "{how}");
        assert_eq!(last_state(&r), Some(Live::Idle), "{how}");
        assert_eq!(take_free(&r), Some(true), "{how}");
        // `unproved`: in doubt, settled withdrawn, pending_settled; no row of span or state.
        r.clear();
        r.harness(json!({"t": "unproved", "instance": 1}));
        assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::NoEcho)], "{how}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn], "{how}");
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Withdrawn, .. })), "{how}");
        assert!(r.sent.iter().all(|f| !matches!(f, ToDaemon::State { .. } | ToDaemon::TurnEnded { .. })), "{how}: {:?}", r.sent);
    }
}

#[test]
fn k3_a_request_with_no_word_stays_open_until_the_harness_dies() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.harness(json!({"t": "say", "text": "later"}));
    assert!(r.outcomes("order:a1").is_empty());
    assert!(settled_of(&r, seq).is_empty());
    ended(&mut r);
    assert_eq!(r.outcomes("order:a1"), vec![How::InDoubt(Doubt::Gone)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
}

#[test]
fn k4_resolved_then_proved_of_the_same_answer() {
    // Nothing between: done, one settled row, answered.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);

    // After the request was settled: the answer becomes done and that is sent; the request's
    // one settled row stays withdrawn; it is in no take and no hello; a later answer: ended.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    r.clear();
    r.harness(json!({"t": "proved", "instance": 1}));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Outcome { how: How::Done(Done::Answered), .. })), "{:?}", r.sent);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    r.frame(FromDaemon::More);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Take { open, .. }) if open.is_empty()));
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.pending.is_empty()));
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.ask(answer("order:a2", 1, seq, "decline"));
    assert_eq!(r.outcomes("order:a2"), vec![How::NotWritten(Unwritten::RequestEnded)]);
}

#[test]
fn k5_a_word_moves_the_record_of_its_own_number_and_no_other() {
    // One answer in doubt (number 1); words that name another request move nothing.
    let mut r = Rig::new(1);
    r.up();
    let doubted = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:d", 1, doubted, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    let open = asks(&mut r, 20, Some("h1")); // 2: open, no answer
    let done = asks(&mut r, 21, Some("h1")); // 3: answered and proved
    r.ask(answer("order:done", 1, done, "accept"));
    r.harness(json!({"t": "proved", "instance": 3}));
    let none = asks(&mut r, 22, Some("h1")); // 4: settled with no answer
    r.harness(json!({"t": "resolved", "req": 22}));
    // 5: open with an answer written, its harness's id 99: a word of number 99 is not its.
    let tricky = asks(&mut r, 99, Some("h1"));
    r.ask(answer("order:tricky", 1, tricky, "accept"));
    for n in [2, 3, 4, 99] {
        r.harness(json!({"t": "proved", "instance": n}));
    }
    // The answer's table, its column "in doubt": a late `unproved` is nothing; a late
    // refusal is logged, and nothing else.
    let logs = |r: &Rig, from: usize| r.effects[from..].iter().filter(|e| matches!(e, Effect::Log(_))).cloned().collect::<Vec<_>>();
    let from = r.effects.len();
    r.harness(json!({"t": "unproved", "instance": 1}));
    assert_eq!(logs(&r, from), vec![], "a late unproved is nothing");
    let from = r.effects.len();
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    assert!(matches!(&logs(&r, from)[..], [Effect::Log(l)] if l.contains("AnswerRefused") && l.contains("in doubt")), "a late refusal is logged: {:?}", logs(&r, from));
    assert_eq!(r.outcomes("order:d"), vec![How::InDoubt(Doubt::NoEcho)]);
    assert!(settled_of(&r, open).is_empty());
    assert_eq!(settled_of(&r, done), vec![Settled::Answered]);
    assert_eq!(settled_of(&r, none), vec![Settled::Withdrawn]);
    assert_eq!(r.outcomes("order:done"), vec![How::Done(Done::Answered)]);
    assert!(r.outcomes("order:tricky").is_empty());
    assert!(settled_of(&r, tricky).is_empty());

    // The same harness's id, another request: each proof moves its own number's answer.
    let mut r = Rig::new(1);
    r.up();
    let first = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:first", 1, first, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    let second = asks(&mut r, 7, Some("h1")); // number 2, id 7 again
    r.ask(answer("order:second", 1, second, "accept"));
    r.harness(json!({"t": "proved", "instance": 2}));
    assert_eq!(r.outcomes("order:second"), vec![How::Done(Done::Answered)]);
    assert_eq!(r.outcomes("order:first"), vec![How::InDoubt(Doubt::NoEcho)]);
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:first"), vec![How::InDoubt(Doubt::NoEcho), How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, first), vec![Settled::Withdrawn]);
    // The same, the later one open with no answer: `resolved` of 7 names the later alone
    // (the earlier's was read, so one is owed).
    let mut r = Rig::new(1);
    r.up();
    let first = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:first", 1, first, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "unproved", "instance": 1}));
    let second = asks(&mut r, 7, Some("h1"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, second), vec![Settled::Withdrawn]);
    assert_eq!(r.outcomes("order:first"), vec![How::InDoubt(Doubt::NoEcho)]);

    // An earlier request settled and still owed its `resolved`: A (7) answered and proved;
    // B opens with 7; two frames `resolved` of 7 name nothing; B's answer, its proof.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a", 1, a, "accept"));
    r.harness(json!({"t": "proved", "instance": 1}));
    let b = asks(&mut r, 7, Some("h1"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert!(settled_of(&r, b).is_empty());
    r.frame(FromDaemon::More);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Take { open, .. }) if open == &vec![b]));
    assert_eq!(settled_of(&r, a), vec![Settled::Answered]);
    r.ask(answer("order:b", 1, b, "decline"));
    assert_eq!(answer_line(&r, "order:b").map(|v| v["instance"].clone()), Some(json!(2)));
    r.harness(json!({"t": "proved", "instance": 2}));
    assert_eq!(r.outcomes("order:b"), vec![How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, b), vec![Settled::Answered]);

    // Two open at once, answered in reverse order, completing apart.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 8, Some("h1"));
    r.ask(answer("order:b", 1, b, "decline"));
    r.ask(answer("order:a", 1, a, "accept"));
    assert_eq!(answer_line(&r, "order:b").map(|v| (v["req"].clone(), v["instance"].clone(), v["payload"].clone())), Some((json!(8), json!(2), json!("decline"))));
    assert_eq!(answer_line(&r, "order:a").map(|v| (v["req"].clone(), v["instance"].clone(), v["payload"].clone())), Some((json!(7), json!(1), json!("accept"))));
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a"), vec![How::Done(Done::Answered)]);
    assert!(r.outcomes("order:b").is_empty());
    assert!(settled_of(&r, b).is_empty());
    r.harness(json!({"t": "proved", "instance": 2}));
    assert_eq!(r.outcomes("order:b"), vec![How::Done(Done::Answered)]);

    // Two of one id that both await a reply: no answer line for either, never marked; at
    // the death both are gone and no answer is in doubt.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:b", 1, b, "accept"));
    r.ask(answer("order:a", 1, a, "accept"));
    r.ask(answer("order:b2", 1, b, "decline"));
    assert!(r.written.iter().all(|(v, _)| v["t"] != "answer"));
    for x in ["order:b", "order:a", "order:b2"] {
        assert_eq!(r.outcomes(x), vec![How::NotWritten(Unwritten::CannotRead)], "{x}");
    }
    assert!(settled_of(&r, a).is_empty() && settled_of(&r, b).is_empty());
    assert_eq!(last_state(&r), Some(Live::Blocked));
    ended(&mut r);
    assert_eq!(settled_of(&r, a), vec![Settled::Gone]);
    assert_eq!(settled_of(&r, b), vec![Settled::Gone]);
    for x in ["order:b", "order:a", "order:b2"] {
        assert_eq!(r.outcomes(x), vec![How::NotWritten(Unwritten::CannotRead)], "{x}");
    }
}

// ---- a request that holds nothing, and its limit (sidecar.md 4.5, 14.1.3 commit 2) ------

/// A request of harness id `req` that holds nothing, with a limit of `ms` if given.
fn offers(r: &mut Rig, req: u64, h: Option<&str>, ms: Option<u64>) -> u64 {
    r.harness(json!({"t": "request", "req": req, "turn": h, "kind": "denied", "options": ["approve_retry"], "holds": false, "expires_ms": ms}));
    opened(r)
}

fn request_timers(r: &Rig) -> Vec<(u64, std::time::Duration)> {
    r.effects.iter().filter_map(|e| match e { Effect::SetTimer(workriver_sidecar::core::Timer::Request(s), d) => Some((*s, *d)), _ => None }).collect()
}

fn row_of(r: &Rig, seq: u64) -> workriver_sidecar::file::Row {
    rows_of(r, false).into_iter().find(|x| x.seq == seq).unwrap()
}

#[test]
fn h1_a_request_that_holds_nothing_changes_nothing_under_way() {
    // Idle: the state, the span, its count and `free` are what they were; then a prompt is
    // written.
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    let seq = offers(&mut r, 5, None, None);
    assert!(r.sent.iter().all(|f| !matches!(f, ToDaemon::State { .. } | ToDaemon::TurnEnded { .. })), "{:?}", r.sent);
    assert_eq!(take_free(&r), Some(true));
    assert!(matches!(r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Take { .. })), Some(ToDaemon::Take { turn: None, open, .. }) if open == &vec![seq]));
    assert!(rows_of(&r, false).iter().all(|x| x.kind != "turn"), "no span begun");
    assert_eq!(row_of(&r, seq).turn, 0, "the last span, none yet");
    r.ask(prompt("prompt:m1/human", 1, "quick"));
    assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    // In `hello.pending`.
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.pending.iter().any(|p| p.request == seq)));

    // While a turn runs: `working`, not `blocked`; the span ends with the turn.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.clear();
    let seq = offers(&mut r, 5, Some("h1"), None);
    assert!(r.sent.iter().all(|f| !matches!(f, ToDaemon::State { .. })));
    assert_eq!(row_of(&r, seq).turn, 1, "the span it came in");
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.turn_ends().len(), 1);
    assert_eq!(last_state(&r), Some(Live::Idle));
    assert_eq!(take_free(&r), Some(true));
    // The first word outside a span: no span begins; a later turn is span 2.
    r.clear();
    offers(&mut r, 6, Some("h9"), None);
    assert!(rows_of(&r, false).iter().filter(|x| x.kind == "turn" && x.body["phase"] == "started").count() == 1);
    assert_eq!(take_free(&r), Some(true));

    // `after_turn`: the refusal read while such a request is open and a turn runs; the
    // close comes when the turn ends, not for the request.
    for order in ["request first", "refusal first"] {
        let mut r = Rig::new(1);
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        let offer = json!({"t": "request", "req": 5, "turn": "h1", "kind": "denied", "options": ["approve_retry"], "holds": false});
        if order == "request first" {
            r.harness(offer.clone());
        }
        r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
        if order == "refusal first" {
            r.harness(offer);
        }
        assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })), "{order}");
        r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
        assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })), "{order}");
    }
}

#[test]
fn h2_a_limit_settles_an_unanswered_request_and_writes_nothing() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    let seq = offers(&mut r, 5, None, Some(60_000));
    let row = row_of(&r, seq);
    let at = humantime::parse_rfc3339(&row.at).unwrap();
    assert_eq!(row.body["expires"], json!(humantime::format_rfc3339_millis(at + std::time::Duration::from_secs(60)).to_string()));
    assert_eq!(request_timers(&r), vec![(seq, std::time::Duration::from_secs(60))]);
    r.clear();
    r.later(std::time::Duration::from_secs(60));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { request, how: Settled::Withdrawn, .. } if *request == seq)));
    assert!(r.written.is_empty());
}

#[test]
fn h3_a_limit_leaves_a_written_answer_to_its_word() {
    for word in ["proved", "answer_refused"] {
        let mut r = Rig::new(1);
        r.up();
        let seq = offers(&mut r, 5, None, Some(60_000));
        r.ask(answer("order:a1", 1, seq, "approve_retry"));
        r.later(std::time::Duration::from_secs(60));
        r.step(Input::Timer(workriver_sidecar::core::Timer::Request(seq)));
        assert!(settled_of(&r, seq).is_empty(), "{word}");
        assert!(r.outcomes("order:a1").is_empty(), "{word}");
        r.harness(json!({"t": word, "instance": 1}));
        if word == "proved" {
            assert_eq!(r.outcomes("order:a1"), vec![How::Done(Done::Answered)]);
            assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
        } else {
            assert_eq!(r.outcomes("order:a1"), vec![How::Refused]);
            assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
        }
    }
}

#[test]
fn h4_an_answer_after_the_limit_finds_the_request_ended() {
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(std::time::Duration::from_secs(60));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Request(seq)));
    r.ask(answer("order:a1", 1, seq, "approve_retry"));
    assert_eq!(r.outcomes("order:a1"), vec![How::NotWritten(Unwritten::RequestEnded)]);
}

/// The limit is the instant the `request` row records (4.5); the timer only wakes the core.
/// Every input compares its time with that instant: past it, an answer and the timer that
/// are ready together find the request settled in either order, and `hello` does not list
/// it; before it, the timer settles nothing and asks again for what is left.
#[test]
fn h4_the_limit_is_the_instant_the_row_records() {
    use workriver_sidecar::core::Timer;
    for order in ["answer first", "timer first"] {
        let mut r = Rig::new(1);
        r.up();
        let seq = offers(&mut r, 5, None, Some(60_000));
        r.later(std::time::Duration::from_secs(60));
        if order == "answer first" {
            r.ask(answer("order:a1", 1, seq, "approve_retry"));
            r.step(Input::Timer(Timer::Request(seq)));
        } else {
            r.step(Input::Timer(Timer::Request(seq)));
            r.ask(answer("order:a1", 1, seq, "approve_retry"));
        }
        assert_eq!(r.outcomes("order:a1"), vec![How::NotWritten(Unwritten::RequestEnded)], "{order}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn], "{order}");
        assert!(answer_line(&r, "order:a1").is_none(), "{order}: an answer written after the limit");
    }
    // `hello` after the instant, the timer not yet given: the request is settled, not listed.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.step(Input::Disconnected);
    r.later(std::time::Duration::from_secs(60));
    r.clear();
    r.step(Input::Connected);
    assert!(matches!(r.sent.first(), Some(ToDaemon::Hello(h)) if h.pending.iter().all(|p| p.request != seq)), "hello.pending after the limit: {:?}", r.sent.first());
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    // The timer before the instant (a clock that runs another way than the loop's): nothing
    // settles, and one timer is asked for what is left.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(std::time::Duration::from_secs(20));
    r.clear();
    r.step(Input::Timer(Timer::Request(seq)));
    assert!(settled_of(&r, seq).is_empty());
    let left = request_timers(&r);
    assert!(matches!(&left[..], [(s, d)] if *s == seq && *d < std::time::Duration::from_secs(40) && *d > std::time::Duration::from_secs(39)), "{left:?}");
}

/// What is reported was made durable first (4.4): a request whose limit passed while the
/// connection was down is settled by the input that makes it again, and that input's `hello`
/// comes after the commit of the `settled` row, with that row in its `head`.
#[test]
fn h4_hello_after_a_limit_passed_while_disconnected_comes_after_its_commit() {
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.step(Input::Disconnected);
    r.later(std::time::Duration::from_secs(60));
    r.clear();
    let effects = r.step(Input::Connected);
    let settled = rows_of(&r, false).into_iter().find(|x| x.kind == "settled" && x.body["request"] == seq).expect("settled at the limit").seq;
    let commit = effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.rows.iter().any(|x| x.seq == settled))).expect("the settled row's commit");
    let hello = effects.iter().position(|e| matches!(e, Effect::Send(ToDaemon::Hello(_)))).expect("hello");
    assert!(commit < hello, "hello at effect {hello}, the settled row's commit at effect {commit}");
    let Effect::Send(ToDaemon::Hello(h)) = &effects[hello] else { unreachable!() };
    assert!(h.head >= settled && h.pending.iter().all(|p| p.request != seq), "{h:?}");
}

#[test]
fn head_timer_after_a_limit_reports_the_settlement() {
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(std::time::Duration::from_secs(60));
    let effects = r.step(Input::Timer(workriver_sidecar::core::Timer::Head));
    let settled = rows_of(&r, false).into_iter().find(|x| x.kind == "settled" && x.body["request"] == seq).expect("settled at the limit").seq;
    assert!(effects.iter().any(|e| matches!(e, Effect::Send(ToDaemon::Head { head }) if *head == settled)));
}

#[test]
fn h5_no_limit_for_a_request_that_holds_and_a_late_timer_does_nothing() {
    // A limit on a request that holds: no timer, no `expires`.
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    r.harness(json!({"t": "request", "req": 5, "kind": "command", "options": ["accept"], "expires_ms": 60_000}));
    let seq = opened(&r);
    assert!(request_timers(&r).is_empty());
    assert!(row_of(&r, seq).body.get("expires").is_none());
    // The harness dies before the timer: gone; the late timer does nothing.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    ended(&mut r);
    r.step(Input::Timer(workriver_sidecar::core::Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    // The timer after the request settled: nothing.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.harness(json!({"t": "resolved", "req": 5}));
    r.step(Input::Timer(workriver_sidecar::core::Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
}

#[test]
fn h7_a_resolved_request_with_an_answer_written_holds_nothing() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    assert_eq!(last_state(&r), Some(Live::Blocked));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(last_state(&r), Some(Live::Working));
    r.frame(FromDaemon::More);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Take { open, .. }) if open == &vec![seq]));
    r.ask(answer("order:a2", 1, seq, "decline"));
    assert_eq!(r.outcomes("order:a2"), vec![How::NotWritten(Unwritten::InProgress)]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.turn_ends().len(), 1);
    r.harness(json!({"t": "proved", "instance": 1}));
    assert_eq!(r.outcomes("order:a1"), vec![How::Done(Done::Answered)]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);

    // With a second request that holds open beside it: still blocked; the span stays open at
    // the turn's end until the second is resolved.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    let other = asks(&mut r, 8, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(last_state(&r), Some(Live::Blocked));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.turn_ends().is_empty());
    r.harness(json!({"t": "resolved", "req": 8}));
    assert_eq!(settled_of(&r, other), vec![Settled::Withdrawn]);
    assert_eq!(r.turn_ends().len(), 1);
}

#[test]
fn h8_a_refusal_with_after_turn_and_an_answer_written() {
    // A refused sidecar sends nothing: the outcomes are read from its file.
    let outcomes = |r: &Rig, action: &str| -> Vec<How> {
        rows_of(r, false).into_iter().filter(|x| x.kind == "outcome" && x.body["action"] == action).map(|x| serde_json::from_value(x.body["how"].clone()).unwrap()).collect()
    };
    let refuse = |r: &mut Rig| r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
    let closes = |r: &Rig| r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. }));
    // (a) A request that holds, an answer written, a turn runs: the close at once.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.clear();
    refuse(&mut r);
    assert!(closes(&r));
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    assert_eq!(outcomes(&r, "order:a1"), vec![How::InDoubt(Doubt::Gone)]);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Take { .. })));
    // (b) Its `resolved` read while the turn runs: the refusal does not close; the turn's
    // end does; a late `unproved` does nothing.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.ask(answer("order:a1", 1, seq, "accept"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.clear();
    refuse(&mut r);
    assert!(!closes(&r));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(closes(&r));
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    assert_eq!(outcomes(&r, "order:a1"), vec![How::InDoubt(Doubt::Gone)]);
    r.harness(json!({"t": "unproved", "instance": 1}));
    assert_eq!(outcomes(&r, "order:a1"), vec![How::InDoubt(Doubt::Gone)]);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Take { .. })));
    // (c) The refusal while a turn runs and nothing is open; then a request that holds: the
    // close at once.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    refuse(&mut r);
    r.clear();
    r.harness(json!({"t": "request", "req": 7, "turn": "h1", "kind": "command", "options": ["accept"]}));
    let seq = rows_of(&r, false).into_iter().find(|x| x.kind == "request").unwrap().seq;
    assert!(closes(&r));
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Take { .. })));
}

/// A rig of `generation` on `path` whose launch has the guide `hash`, and resumes `resume`.
fn guided(path: &std::path::Path, generation: u32, hash: Option<&str>, resume: Option<&str>) -> Rig {
    let mut l = workriver_sidecar::testing::launch(generation, std::path::Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", path.parent().unwrap());
    l.guide = hash.map(|h| workriver_sidecar::launch::Guide { hash: h.into(), text: format!("the guide {h}") });
    l.resume = resume.map(str::to_owned);
    Rig::launched(path, l, fake::Fake::default())
}

/// Connected, the first `owed`, `events`, the harness started and up on `session`, with the
/// guide a new session was given, if any.
fn up_on(r: &mut Rig, session: &str, guide: Option<&str>) {
    r.step(Input::Connected);
    r.owed(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": session, "guide": guide}));
}

/// The guide the prompt for `action` was written with, and its row's.
fn prompt_guide(r: &Rig, action: &str) -> (Option<String>, Option<String>) {
    let write = r.written.iter().find(|(v, _)| v["t"] == "prompt" && v["id"] == action).map(|(v, _)| v["guide"].as_str().map(str::to_owned)).expect("the prompt was written");
    let row = rows_of(r, false).into_iter().find(|x| x.kind == "prompt" && x.body["action"] == action).map(|x| x.body["guide"].as_str().map(str::to_owned)).expect("its row");
    (write, row)
}

/// A prompt to the harness, confirmed by its echo in its own harness turn, which then ends.
fn prompted(r: &mut Rig, action: &str, h: &str) {
    r.ask(prompt(action, r.generation, "do"));
    r.harness(json!({"t": "started", "turn": h}));
    r.harness(json!({"t": "echo", "id": action, "turn": h}));
    r.harness(json!({"t": "ended", "turn": h, "how": "completed"}));
}

#[test]
fn g1_a_session_is_given_the_guide_it_does_not_hold_until_an_echo() {
    let text = |h: &str| format!("the guide {h}");
    // A new session: the harness was given it at its start.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let mut r = guided(&path, 1, Some("g1"), None);
    up_on(&mut r, "s1", Some("g1"));
    assert_eq!(rows_of(&r, false).iter().find(|x| x.kind == "launch").unwrap().body["guide"], "g1");
    prompted(&mut r, "prompt:m1/human", "h1");
    assert_eq!(prompt_guide(&r, "prompt:m1/human"), (None, None));
    drop(r);
    // A resumed one whose file has that hash: nothing is given.
    let mut r = guided(&path, 2, Some("g1"), Some("s1"));
    up_on(&mut r, "s1", None);
    assert!(rows_of(&r, false).iter().filter(|x| x.kind == "launch").all(|x| x.generation == 1 || x.body.get("guide").is_none()));
    prompted(&mut r, "prompt:m2/human", "h2");
    assert_eq!(prompt_guide(&r, "prompt:m2/human"), (None, None));
    drop(r);
    // One whose file has another: the next prompt carries it, until one carrying it is
    // echoed; one with no echo (refused) leaves it to the next.
    let mut r = guided(&path, 3, Some("g2"), Some("s1"));
    up_on(&mut r, "s1", None);
    r.ask(prompt("prompt:m3/human", 3, "do"));
    assert_eq!(prompt_guide(&r, "prompt:m3/human"), (Some(text("g2")), Some("g2".into())));
    r.harness(json!({"t": "refused", "id": "prompt:m3/human", "error": "no"}));
    prompted(&mut r, "prompt:m4/human", "h4");
    assert_eq!(prompt_guide(&r, "prompt:m4/human"), (Some(text("g2")), Some("g2".into())), "with no echo the next prompt carries it again");
    prompted(&mut r, "prompt:m5/human", "h5");
    assert_eq!(prompt_guide(&r, "prompt:m5/human"), (None, None), "after its echo none");
    drop(r);
    // The file's last confirmed prompt with a guide is what the session holds.
    let mut r = guided(&path, 4, Some("g2"), Some("s1"));
    up_on(&mut r, "s1", None);
    prompted(&mut r, "prompt:m6/human", "h6");
    assert_eq!(prompt_guide(&r, "prompt:m6/human"), (None, None));
    drop(r);
    // Another session of the same file holds nothing of it.
    let mut r = guided(&path, 5, Some("g2"), Some("s9"));
    up_on(&mut r, "s9", None);
    prompted(&mut r, "prompt:m7/human", "h7");
    assert_eq!(prompt_guide(&r, "prompt:m7/human"), (Some(text("g2")), Some("g2".into())));
    drop(r);
    // A resume that came up on another session than the one asked: a new session, which
    // holds nothing of what the file recorded of the one asked.
    let mut r = guided(&path, 6, Some("g2"), Some("s1"));
    up_on(&mut r, "s8", None);
    prompted(&mut r, "prompt:m8/human", "h8");
    assert_eq!(prompt_guide(&r, "prompt:m8/human"), (Some(text("g2")), Some("g2".into())));
    // One with no file.
    let dir = tempfile::tempdir().unwrap();
    let mut r = guided(&dir.path().join("output.sqlite"), 1, Some("g1"), Some("s1"));
    up_on(&mut r, "s1", None);
    prompted(&mut r, "prompt:m1/human", "h1");
    assert_eq!(prompt_guide(&r, "prompt:m1/human"), (Some(text("g1")), Some("g1".into())));
}

#[test]
fn g2_no_guide_is_given_and_no_row_has_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = guided(&dir.path().join("output.sqlite"), 1, None, None);
    up_on(&mut r, "s1", None);
    prompted(&mut r, "prompt:m1/human", "h1");
    prompted(&mut r, "prompt:m2/human", "h2");
    assert!(r.written.iter().all(|(v, _)| v.get("guide").is_none()));
    assert!(rows_of(&r, true).iter().all(|x| x.body.get("guide").is_none()));
}

#[test]
fn g3_the_turn_row_has_the_last_harness_turns_usage_and_diff() {
    let mut r = Rig::new(1);
    r.up();
    r.ask(prompt("prompt:m1/human", 1, "one"));
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    // A second prompt joins the span before the first harness turn ends.
    r.ask(prompt("prompt:m2/human", 1, "two"));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed", "usage": {"n": 1}, "diff": "d1"}));
    assert!(!rows_of(&r, false).iter().any(|x| x.kind == "turn" && x.body["phase"] == "ended"), "the span goes on");
    r.harness(json!({"t": "started", "turn": "h2"}));
    r.harness(json!({"t": "echo", "id": "prompt:m2/human", "turn": "h2"}));
    r.harness(json!({"t": "ended", "turn": "h2", "how": "completed", "usage": {"n": 2}, "diff": "d2"}));
    let end = rows_of(&r, false).into_iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended").expect("the span's end");
    assert_eq!((end.body["usage"].clone(), end.body["diff"].clone()), (json!({"n": 2}), json!("d2")));
}

/// Rule C: usage and diff are what the harness said of one harness turn. When the span's
/// last harness turn never reported its end (the close, or the harness's death, ends the
/// span), the turn row carries none, not the previous turn's.
#[test]
fn g3_a_last_harness_turn_that_never_ended_gives_no_usage_or_diff() {
    for by in ["close", "death"] {
        let mut r = Rig::new(1);
        r.up();
        r.ask(prompt("prompt:m1/human", 1, "one"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
        r.ask(prompt("prompt:m2/human", 1, "two"));
        r.harness(json!({"t": "ended", "turn": "h1", "how": "completed", "usage": {"n": 1}, "diff": "d1"}));
        r.harness(json!({"t": "started", "turn": "h2"}));
        r.harness(json!({"t": "echo", "id": "prompt:m2/human", "turn": "h2"}));
        if by == "close" {
            r.ask(close(1));
        }
        ended(&mut r);
        let end = rows_of(&r, false).into_iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended").expect("the span's end");
        assert_eq!(end.body["how"], "unknown", "{by}");
        assert!(end.body["usage"].is_null() && end.body.get("diff").is_none(), "{by}: the previous harness turn's usage or diff: {}", end.body);
    }
}

#[test]
fn g4_a_harness_the_table_does_not_have_makes_no_adapter_and_no_marker() {
    let dir = tempfile::tempdir().unwrap();
    let l = workriver_sidecar::testing::launch(1, std::path::Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", dir.path());
    let e = workriver_sidecar::adapter::Environment::new(Vec::new());
    let err = workriver_sidecar::adapter::make("nosuch", &l, &e).err().expect("no adapter");
    assert!(err.contains("nosuch"), "{err}");
    assert_eq!(workriver_sidecar::adapter::second_marker("nosuch", Some("1"), "s1"), None);
}

#[test]
fn c2_waits_is_called_for_each_more_read_while_the_quota_holds_and_for_nothing_else() {
    let mut r = Rig::new(1);
    r.up();
    let waits = |r: &Rig| r.written.iter().filter(|(v, _)| v["t"] == "waits").count();
    r.frame(FromDaemon::More);
    assert_eq!(waits(&r), 0, "no quota known");
    r.harness(json!({"t": "quota"}));
    r.frame(FromDaemon::More);
    r.frame(FromDaemon::More);
    assert_eq!(waits(&r), 2);
    r.ask(prompt("prompt:m1/human", 1, "do"));
    r.owed(vec![]);
    assert_eq!(waits(&r), 2, "an ask and an owed are not `more`");
    r.harness(json!({"t": "quota_back"}));
    r.frame(FromDaemon::More);
    assert_eq!(waits(&r), 2);
}
