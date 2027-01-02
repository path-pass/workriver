//! Directed tests of the core (sidecar.md 4.4), driven one input at a time over a real file.

mod common;

use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use workriver_sidecar::core::{EXIT_UNAUTHORIZED, Effect, Input, MINUTE, Retry, Timer, WINDOW};
use workriver_sidecar::file::{EntryKind, EntryWrite, Reader, Tx};
use workriver_sidecar::protocol::{CloseOutcome, EntryState, FromDaemon, Given, Live, Settled, ToDaemon, TurnHow};

const M1: &str = "prompt:m1/human";
const M2: &str = "prompt:m2/human";

fn writes_after_close(r: &Rig) -> usize {
    let close = r.effects.iter().position(|e| matches!(e, Effect::EndHarness { .. }) || matches!(e, Effect::Exit(_)));
    match close {
        Some(i) => r.effects[i..].iter().filter(|e| matches!(e, Effect::Write { .. })).count(),
        None => 0,
    }
}

fn rows_of(r: &Rig, raw: bool) -> Vec<workriver_sidecar::file::Row> {
    let rd = Reader::open(&r.path).unwrap();
    rd.read(&workriver_sidecar::file::Read { raw, ..workriver_sidecar::file::Read::page(workriver_sidecar::file::Page::After(0), 500) })
        .unwrap()
        .items
        .into_iter()
        .map(|i| i.row().unwrap().clone())
        .collect()
}

/// The harness's processes are gone, with nothing left of the forced end's time.
fn ended(r: &mut Rig) {
    ended_with(r, Duration::ZERO);
}

fn ended_with(r: &mut Rig, left: Duration) {
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left, leader_gone: true });
}

/// The `seq` of the request the last `pending_added` reported.
fn opened(r: &Rig) -> u64 {
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::PendingAdded(a) => Some(a.seq), _ => None }).expect("a request opened")
}

/// The `settled` rows of request `seq`, in order.
fn settled_of(r: &Rig, seq: u64) -> Vec<Settled> {
    rows_of(r, false).into_iter().filter(|x| x.kind == "settled" && x.body["request"] == seq).map(|x| serde_json::from_value(x.body["how"].clone()).unwrap()).collect()
}

/// A request of harness id `req` in harness turn `h`; its `seq`.
fn asks(r: &mut Rig, req: u64, h: Option<&str>) -> u64 {
    r.harness(json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]}));
    opened(r)
}

fn last_state(r: &Rig) -> Option<Live> {
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::State { state, .. } => Some(*state), _ => None })
}

/// The answer line written for entry `id`.
fn answer_line(r: &Rig, id: &str) -> Option<serde_json::Value> {
    r.written.iter().find(|(v, e)| v["t"] == "answer" && e.as_deref() == Some(id)).map(|(v, _)| v.clone())
}

/// The stop lines written, with the entry each carries.
fn stop_lines(r: &Rig) -> Vec<(String, Option<String>)> {
    r.written.iter().filter(|(v, _)| v["t"] == "stop").map(|(v, e)| (v["turn"].as_str().unwrap_or_default().to_owned(), e.clone())).collect()
}

/// The writes that carry out an entry (the adapter's own `begin` carries none).
fn carried(r: &Rig) -> Vec<&(serde_json::Value, Option<String>)> {
    r.written.iter().filter(|(_, e)| e.is_some()).collect()
}

/// The prompt entries written, in order.
fn prompts(r: &Rig) -> Vec<String> {
    r.written.iter().filter(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["id"].as_str().unwrap().to_owned()).collect()
}

/// The state's word of entry `id` in the file.
fn kept(r: &Rig, id: &str) -> String {
    r.kept(id).unwrap_or_else(|| panic!("no entry {id}")).0
}

/// The index of the first effect that is a commit with an entry write for which `f` holds.
fn commit_of(r: &Rig, f: impl Fn(&EntryWrite) -> bool) -> Option<usize> {
    r.effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.entries.iter().any(&f)))
}

/// The index of the first write that carries out entry `id`.
fn write_of(r: &Rig, id: &str) -> Option<usize> {
    r.effects.iter().position(|e| matches!(e, Effect::Write { entry: Some(x), .. } if x == id))
}

fn with(f: impl FnOnce(&mut fake::Fake)) -> fake::Fake {
    let mut a = fake::Fake::default();
    f(&mut a);
    a
}

/// A harness turn `h` that runs entry `id`'s message: the harness names it, the model says
/// something, it ends.
fn runs(r: &mut Rig, h: &str, id: &str) {
    r.harness(json!({"t": "started", "turn": h}));
    r.harness(json!({"t": "echo", "id": id, "turn": h}));
    r.harness(json!({"t": "output", "turn": h, "text": "ok"}));
    r.harness(json!({"t": "ended", "turn": h, "how": "completed"}));
}

// ---- a `give` (delivery.md R3; sidecar.md 3.4) ------------------------------------------

/// N1.
#[test]
fn a_delivery_given_twice_is_one_entry_stated_twice() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 1);
    assert_eq!(r.states(M1), vec!["begun"]);
    // Given again, by a `give` of its own, and in the set of the next binding: the same
    // entry, stated as it is, and nothing done again.
    r.give(vec![prompt(M1, 1, "quick")]);
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 1);
    assert_eq!(r.states(M1), vec!["begun", "begun", "begun"]);
    assert_eq!(r.kept(M1), Some(("begun".into(), Some(1), Some(1))));
}

#[test]
fn a_repeat_brings_only_void() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![prompt(M1, 1, "first")]);
    // A repeat with another `what`: nothing of it is taken.
    r.give(vec![prompt(M1, 1, "second")]);
    r.give(vec![prompt(M2, 2, "two")]);
    // A repeat that is void: a to-do entry is taken back.
    r.give(vec![Given { void: true, ..prompt(M2, 2, "two") }]);
    assert_eq!(r.states(M1), vec!["todo", "todo"]);
    assert_eq!(r.states(M2), vec!["todo", "taken_back"]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(prompts(&r), vec![M1]);
    assert_eq!(r.written.iter().find(|(v, _)| v["t"] == "prompt").unwrap().0["text"], "first");
    // A begun one takes `void` and goes on (delivery.md section 7: a take-back of what was
    // begun changes nothing).
    r.give(vec![Given { void: true, ..prompt(M1, 1, "first") }]);
    assert_eq!(r.states(M1).last().map(String::as_str), Some("begun"));
    assert_eq!(kept(&r, M1), "begun");
    // Given void the first time: made and taken back at once.
    r.give(vec![Given { void: true, ..prompt("prompt:m3/human", 3, "three") }]);
    assert_eq!(r.states("prompt:m3/human"), vec!["taken_back"]);
    assert_eq!(kept(&r, "prompt:m3/human"), "taken_back");
}

/// delivery.md section 6: a delivery the data service has as begun and the file does not
/// have (a file that was lost) is made ended `unknown`, and nothing is written.
#[test]
fn a_delivery_given_as_begun_that_the_file_does_not_have_ends_unknown() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![Given { begun: true, ..prompt(M1, 1, "quick") }, Given { begun: true, ..stop("order:s1", 1, 1) }]);
    assert_eq!(r.states(M1), vec!["unknown"]);
    assert_eq!(r.states("order:s1"), vec!["unknown"]);
    assert_eq!(kept(&r, M1), "unknown");
    assert!(carried(&r).is_empty(), "{:?}", r.written);
}

/// The rule of reading (sidecar.md 3.4): a delivery of a kind this build does not have, a
/// `what` that is not its kind's, an answer that is not what its request takes: each is
/// stated ended `not_done`, `cannot_read`; nothing is written and the frame is not refused.
#[test]
fn a_delivery_of_a_kind_this_build_does_not_know_ends_cannot_read() {
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames/give/unknown_kind.json")).unwrap();
    let mut r = Rig::new(2);
    r.up();
    r.frame(FromDaemon::decode(&text).unwrap());
    assert_eq!(r.states("order:o20"), vec!["not_done:cannot_read"]);
    // The file keeps the four kinds it has: an unknown kind has no entry, and is stated so
    // each time it is given.
    assert_eq!(r.kept("order:o20"), None);
    r.frame(FromDaemon::decode(&text).unwrap());
    assert_eq!(r.states("order:o20"), vec!["not_done:cannot_read", "not_done:cannot_read"]);
    // A known kind whose `what` is another's, or not what its kind reads.
    r.give(vec![given("order:x", "stop", json!({"rewind": {"to": 3}}), 200, 0), given("order:y", "stop", json!({"close": {"generation": 2}}), 200, 0)]);
    assert_eq!(r.states("order:x"), vec!["not_done:cannot_read"]);
    assert_eq!(r.states("order:y"), vec!["not_done:cannot_read"]);
    assert_eq!(kept(&r, "order:x"), "not_done:cannot_read");
    // An answer of a shape its request does not take.
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 5, Some("h1"));
    r.give(vec![given("order:z", "answer", json!({"answer": {"generation": 2, "request": seq, "answer": {"freeform": "yes"}}}), 300, 0)]);
    r.give(vec![answer("order:w", 2, seq, "maybe")]);
    assert_eq!(r.states("order:z"), vec!["not_done:cannot_read"]);
    assert_eq!(r.states("order:w"), vec!["not_done:cannot_read"]);
    assert!(carried(&r).is_empty(), "{:?}", r.written);
    assert!(settled_of(&r, seq).is_empty(), "the request stays open");
}

// ---- the look: the order and "free" (delivery.md R4, section 5) -------------------------

/// N2: the sidecar orders, by the two numbers, whatever order the `give` had.
#[test]
fn the_smaller_order_number_goes_first_then_the_smaller_written_number() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h0"}));
    r.give(vec![given("prompt:c", "prompt", json!({"prompt": {"text": "c"}}), 2000, 1), prompt("prompt:b", 2, "b"), prompt("prompt:a", 1, "a")]);
    r.harness(json!({"t": "ended", "turn": "h0", "how": "completed"}));
    runs(&mut r, "h1", "prompt:a");
    runs(&mut r, "h2", "prompt:b");
    runs(&mut r, "h3", "prompt:c");
    assert_eq!(prompts(&r), vec!["prompt:a", "prompt:b", "prompt:c"]);
    assert!(["prompt:a", "prompt:b", "prompt:c"].iter().all(|id| kept(&r, id) == "effect"));
}

#[test]
fn a_stop_an_answer_and_a_close_are_not_held_behind_a_message() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![prompt(M2, 2, "later"), answer("order:a1", 1, seq, "accept"), stop("order:s1", 1, 1)]);
    assert_eq!(r.states(M2), vec!["todo"]);
    assert_eq!(r.states("order:a1"), vec!["begun"]);
    assert_eq!(r.states("order:s1"), vec!["begun"]);
    assert_eq!(stop_lines(&r), vec![("h1".to_owned(), Some("order:s1".to_owned()))]);
    assert!(answer_line(&r, "order:a1").is_some());
    r.give(vec![close(1)]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert_eq!(kept(&r, "close:c1"), "begun");
    assert_eq!(kept(&r, M2), "todo");
    assert_eq!(prompts(&r), vec![M1]);
}

/// N3: one case per clause of "free" (delivery.md section 5).
#[test]
fn a_message_begins_only_when_the_agent_is_free() {
    // The harness is not up.
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.give(vec![prompt(M1, 1, "quick")]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    assert_eq!(r.prompt_writes(M1), 0);
    assert_eq!(r.states(M1), vec!["todo"]);
    r.harness(json!({"t": "up", "session": "s1"}));
    assert_eq!(r.prompt_writes(M1), 0, "up, not recorded");
    let up = r.sent.iter().filter_map(ToDaemon::seq).next_back().unwrap();
    r.frame(FromDaemon::Recorded { seq: up });
    assert_eq!(r.prompt_writes(M1), 1, "up and recorded");

    // A turn runs.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 0);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.prompt_writes(M1), 1, "the turn ended");

    // A request the harness waits on is open.
    let mut r = Rig::new(1);
    r.up();
    asks(&mut r, 7, None);
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 0);
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(r.prompt_writes(M1), 1, "the request ended");

    // A message is begun and has no result.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "silent"), prompt(M2, 2, "quick")]);
    assert_eq!(prompts(&r), vec![M1]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    assert_eq!(kept(&r, M1), "effect");
    assert_eq!(prompts(&r), vec![M1], "its turn still runs");
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(prompts(&r), vec![M1, M2]);

    // The harness cannot be used now (it has a read of that: it is asked, not tried).
    let mut r = Rig::of(1, with(|a| a.reads = true));
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 0);
    r.harness(json!({"t": "usable"}));
    assert_eq!(r.prompt_writes(M1), 1, "usable");

    // A close is begun.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![close(1), prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 0);
    assert_eq!(kept(&r, M1), "todo");
}

// ---- a message the agent asked for (delivery.md section 5) ------------------------------

const ASKED: &str = "prompt:m8/human";
const ASKED2: &str = "prompt:m9/human";

/// The agent works in its turn `h1`, which the user's M1 began, and M2 waits for the turn's end.
fn works() -> Rig {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "work")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "which?"}));
    r.give(vec![prompt(M2, 2, "later")]);
    assert_eq!((kept(&r, M1), prompts(&r)), ("effect".into(), vec![M1.to_owned()]));
    r
}

/// What the harness says of a prompt it takes into the turn that runs.
fn reads(r: &mut Rig, id: &str) {
    r.harness(json!({"t": "accepted", "id": id, "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": id, "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "I see"}));
}

/// Red: one asked for held for the turn's end, two at once, or another message with them.
#[test]
fn a_message_the_agent_asked_for_goes_into_its_running_turn_and_the_others_wait() {
    let mut r = works();
    r.give(vec![asked_for(ASKED2, 4, 1, "blue"), asked_for(ASKED, 3, 1, "red")]);
    assert_eq!(prompts(&r), vec![M1, ASKED], "the first of those asked for, alone");
    reads(&mut r, ASKED);
    assert_eq!(prompts(&r), vec![M1, ASKED, ASKED2]);
    reads(&mut r, ASKED2);
    assert_eq!([M2, ASKED, ASKED2].map(|id| kept(&r, id)), ["todo", "effect", "effect"]);
    assert_eq!(r.kept(ASKED), Some(("effect".into(), Some(1), Some(1))), "in the span of the turn");
    assert_eq!(r.turn_ends().len(), 0);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(prompts(&r), vec![M1, ASKED, ASKED2, M2]);
}

/// Free, the order is the two numbers' alone. Red: one asked for put before an earlier message.
#[test]
fn when_the_agent_is_free_a_message_it_asked_for_waits_for_its_place() {
    let mut r = Rig::new(1);
    r.up();
    asks(&mut r, 7, None);
    r.give(vec![asked_for(ASKED, 3, 1, "red"), prompt(M1, 1, "first")]);
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(prompts(&r), vec![M1]);
}

/// What the request under way when it was written still says is not the model's answer to it: the
/// harness echoes the message as it takes it into the next one. Red: `effect` at that output.
#[test]
fn a_message_put_into_a_running_turn_takes_effect_only_after_its_echo() {
    let mut r = works();
    r.give(vec![asked_for(ASKED, 3, 1, "red")]);
    r.harness(json!({"t": "output", "turn": "h1", "text": "before the reply"}));
    r.harness(json!({"t": "accepted", "id": ASKED, "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "after the reply"}));
    assert_eq!(kept(&r, ASKED), "begun");
    r.harness(json!({"t": "echo", "id": ASKED, "turn": "h1"}));
    assert_eq!(kept(&r, ASKED), "begun");
    r.harness(json!({"t": "output", "turn": "h1", "text": "red it is"}));
    assert_eq!(kept(&r, ASKED), "effect");
}

/// Red: a message whose turn ended without reading it left begun for ever, or begun again.
#[test]
fn a_turn_that_ends_before_it_reads_the_message_ends_it_no_output() {
    let mut r = works();
    r.give(vec![asked_for(ASKED, 3, 1, "red")]);
    r.harness(json!({"t": "accepted", "id": ASKED, "turn": "h1"}));
    r.give(vec![stop("order:s1", 1, 1)]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(r.states(ASKED), vec!["begun", "not_done:no_output"]);
    assert_eq!(prompts(&r), vec![M1, ASKED, M2]);
}

/// Everything that holds a message back holds one asked for too, but the turn. After the turn it
/// is in its place among the others.
#[test]
fn what_holds_any_message_but_the_turn_holds_one_asked_for() {
    // A stop that comes with it, and one whose interrupt is written while the turn still runs.
    for together in [true, false] {
        let mut r = works();
        let (s, a) = (stop("order:s1", 1, 1), asked_for(ASKED, 3, 1, "red"));
        if together {
            r.give(vec![a, s]);
        } else {
            r.give(vec![s]);
            r.step(Input::Written { entry: "order:s1".into() });
            assert_eq!(kept(&r, "order:s1"), "effect");
            r.give(vec![a]);
        }
        r.harness(json!({"t": "output", "turn": "h1", "text": "still"}));
        assert_eq!((stop_lines(&r).len(), kept(&r, ASKED).as_str()), (1, "todo"), "stopped, together: {together}");
        r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
        assert_eq!(prompts(&r), vec![M1, M2], "together: {together}");
    }

    // A request the harness waits on is open.
    let mut r = works();
    asks(&mut r, 7, Some("h1"));
    r.give(vec![asked_for(ASKED, 3, 1, "red")]);
    assert_eq!(kept(&r, ASKED), "todo");
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(kept(&r, ASKED), "begun");

    // The harness cannot be used now.
    let mut r = Rig::of(1, with(|a| a.reads = true));
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.give(vec![asked_for(ASKED, 3, 1, "red")]);
    assert_eq!(kept(&r, ASKED), "todo");
}

/// An answer is let into the work it was asked in alone. Red: one to an earlier start's question
/// put into what a later start does: answered after the change, or in the file since before it.
#[test]
fn an_answer_to_what_an_earlier_start_asked_waits_as_any_message() {
    for kept_before in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        let (m, a) = (prompt(M1, 1, "other work"), asked_for(ASKED, 3, 1, "red"));
        if kept_before {
            let mut r = Rig::on(&path, 1);
            r.up();
            asks(&mut r, 7, None);
            r.give(vec![m.clone(), a.clone()]);
            assert_eq!([M1, ASKED].map(|id| kept(&r, id)), ["todo", "todo"]);
        }
        let mut r = Rig::on(&path, 2);
        r.up();
        r.give(vec![m]);
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
        r.harness(json!({"t": "output", "turn": "h1", "text": "on it"}));
        r.give(vec![a]);
        assert_eq!((kept(&r, ASKED), prompts(&r)), ("todo".into(), vec![M1.to_owned()]), "kept before: {kept_before}");
        r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
        assert_eq!(prompts(&r), vec![M1, ASKED], "kept before: {kept_before}");
    }
}

/// Taken back or closed while it waits, it is never written. Red: written after either.
#[test]
fn a_message_asked_for_is_taken_back_and_closed_over_as_any_other() {
    for closed in [false, true] {
        let mut r = works();
        asks(&mut r, 7, Some("h1"));
        let a = asked_for(ASKED, 3, 1, "red");
        r.give(vec![a.clone()]);
        r.give(vec![if closed { close(1) } else { Given { void: true, ..a } }]);
        r.harness(json!({"t": "resolved", "req": 7}));
        assert_eq!(kept(&r, ASKED), if closed { "todo" } else { "taken_back" });
        assert_eq!(prompts(&r), vec![M1]);
    }
}

/// Red: a second write for one given again by a new connection.
#[test]
fn a_message_asked_for_given_again_after_a_reconnect_is_written_once() {
    let mut r = works();
    let a = asked_for(ASKED, 3, 1, "red");
    r.give(vec![a.clone()]);
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.give(vec![Given { begun: true, ..a.clone() }]);
    reads(&mut r, ASKED);
    r.give(vec![a]);
    assert_eq!((r.prompt_writes(ASKED), kept(&r, ASKED).as_str()), (1, "effect"));
}

// ---- begun, then the bytes (delivery.md R5) ---------------------------------------------

#[test]
fn begun_is_committed_before_the_first_byte() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    r.give(vec![prompt(M1, 1, "quick")]);
    let made = commit_of(&r, |w| matches!(w, EntryWrite::Make { id, .. } if id == M1)).expect("made");
    let begun = commit_of(&r, |w| matches!(w, EntryWrite::Begin { id, .. } if id == M1)).expect("begun");
    let write = write_of(&r, M1).expect("written");
    assert!(made < begun && begun < write, "{:?}", r.effects);
    // The prompt row is in the commit of `begun`.
    let Effect::Commit(tx) = &r.effects[begun] else { unreachable!() };
    assert!(tx.rows.iter().any(|x| x.kind == "prompt" && x.body["id"] == M1));

    // A stop and an answer the same.
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.clear();
    r.give(vec![stop("order:s1", 1, 1), answer("order:a1", 1, seq, "accept")]);
    for id in ["order:s1", "order:a1"] {
        let begun = commit_of(&r, |w| matches!(w, EntryWrite::Begin { id: x, .. } if x == id)).expect("begun");
        let write = write_of(&r, id).expect("written");
        assert!(begun < write, "{id}: {:?}", r.effects);
    }
}

#[test]
fn a_begun_message_whose_harness_died_ends_unknown() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "silent")]);
    ended(&mut r);
    assert_eq!(r.states(M1), vec!["begun", "unknown"]);
    assert_eq!(kept(&r, M1), "unknown");
    let unknown = r.sent.iter().position(|f| matches!(f, ToDaemon::Entry(e) if e.id == M1 && matches!(e.state, EntryState::Ended { .. }))).unwrap();
    let stopped = r.sent.iter().position(|f| matches!(f, ToDaemon::Stopped { .. })).unwrap();
    assert!(unknown < stopped);
}

// ---- a new start (delivery.md R7) -------------------------------------------------------

#[test]
fn a_new_start_goes_on_with_the_entries_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.give(vec![prompt(M1, 1, "quick")]);
        ended(&mut r);
        assert_eq!(kept(&r, M1), "todo");
    }
    let mut r = Rig::on(&path, 2);
    r.up();
    assert_eq!(r.prompt_writes(M1), 1);
    assert_eq!(r.kept(M1), Some(("begun".into(), Some(2), Some(1))));
    // Stated on the binding it was begun on.
    assert_eq!(r.states(M1), vec!["begun"]);
}

#[test]
fn a_new_start_ends_what_the_last_began_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.give(vec![prompt(M1, 1, "silent")]);
        // The sidecar is killed: nothing more of it.
    }
    let mut r = Rig::on(&path, 2);
    r.step(Input::Connected);
    assert_eq!(kept(&r, M1), "unknown");
    // The data service has it begun: its `give` names it, and it is stated.
    r.give(vec![Given { begun: true, ..prompt(M1, 1, "silent") }]);
    assert_eq!(r.states(M1), vec!["unknown"]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1"}));
    assert_eq!(r.prompt_writes(M1), 0);
}

/// Interrupt the first prompt at each boundary. The next start uses only the result on disk.
#[test]
fn a_restart_resumes_only_after_a_prompt_result_proves_input() {
    for (cut, outcome) in [
        ("before write", "unknown"),
        ("before echo effects", "unknown"),
        ("after echo effects", "unknown"),
        ("before output commit", "unknown"),
        ("after model output", "effect"),
        ("turn ended without output", "not_done:no_output"),
    ] {
        let used = outcome != "unknown";
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        let hosted = |generation, requested: &str, expected: Option<&str>| {
            let mut launch = workriver_sidecar::testing::launch(generation, std::path::Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", dir.path());
            launch.resume = Some(requested.to_owned());
            Rig::hosted(&path, launch, |effective| {
                assert_eq!(effective.resume.as_deref(), expected, "{cut}: generation {generation}");
                Box::new(fake::Fake::default())
            })
        };
        up_on(&mut Rig::on(&path, 1), "s0", None);
        let mut second = hosted(2, "s0", None);
        second.up();
        let notice = prompt(M1, 1, "Restart notice");
        let effects = second.feed(Input::Frame(FromDaemon::Give { deliveries: vec![notice.clone()] }));
        let write = effects.iter().position(|e| matches!(e, Effect::Write { entry: Some(id), .. } if id == M1)).expect("the notice write");
        for e in &effects[..write] {
            second.perform(e);
        }
        assert_eq!(kept(&second, M1), "begun");
        assert!(prompts(&second).is_empty());
        if cut != "before write" {
            for e in &effects[write..] {
                second.perform(e);
            }
            second.wrote(M1);
            second.harness(json!({"t": "started", "turn": "h1"}));
            let echo = json!({"t": "echo", "turn": "h1", "id": M1});
            if cut == "before echo effects" {
                second.feed(Input::Line(echo.to_string().into_bytes()));
            } else {
                second.harness(echo);
                let output = json!({"t": "output", "turn": "h1", "text": "ok"});
                match cut {
                    "before output commit" => { second.feed(Input::Line(output.to_string().into_bytes())); }
                    "after model output" => { second.harness(output); }
                    "turn ended without output" => { second.harness(json!({"t": "ended", "turn": "h1", "how": "completed"})); }
                    "after echo effects" => {}
                    _ => unreachable!(),
                }
            }
        }
        drop(second);

        let mut third = hosted(3, "s1", used.then_some("s1"));
        let session = if used { "s1" } else { "s2" };
        up_on(&mut third, session, None);
        let launch = rows_of(&third, false).into_iter().find(|r| r.generation == 3 && r.kind == "launch").expect("generation three is up");
        assert_eq!(launch.body["session"], session, "{cut}");
        assert_eq!(launch.body["resumed"], used, "{cut}");
        assert_eq!(kept(&third, M1), outcome, "{cut}");
        third.give(vec![notice, prompt(M2, 2, "Next restart notice")]);
        assert_eq!(third.states(M1).last().map(String::as_str), Some(outcome), "{cut}");
        assert_eq!(prompts(&third), vec![M2], "{cut}");
    }
}

#[test]
fn a_stop_of_a_start_that_is_over_is_not_done() {
    let mut r = Rig::new(2);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![stop("order:s1", 1, 1), answer("order:a1", 1, seq, "accept")]);
    assert_eq!(r.states("order:s1"), vec!["not_done:turn_ended"]);
    assert_eq!(r.states("order:a1"), vec!["not_done:request_ended"]);
    assert!(carried(&r).is_empty());
}

/// The settling function (delivery.md section 5), the same for each way a harness process
/// goes: it died, it was closed, a new start opened its file.
#[test]
fn one_settling_for_every_way_the_process_went() {
    // Start 1 with one of each: a message begun, a message to do, a stop begun, an answer
    // begun to an open request.
    fn busy(r: &mut Rig) -> u64 {
        r.up();
        r.give(vec![prompt(M1, 1, "silent")]);
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.give(vec![prompt(M2, 2, "later"), stop("order:s1", 1, 1)]);
        let seq = asks(r, 7, Some("h1"));
        r.give(vec![answer("order:a1", 1, seq, "accept")]);
        for (id, state) in [(M1, "begun"), (M2, "todo"), ("order:s1", "begun"), ("order:a1", "begun")] {
            assert_eq!(kept(r, id), state, "{id}");
        }
        seq
    }
    let after = |r: &Rig, way: &str| {
        for (id, state) in [(M1, "unknown"), (M2, "todo"), ("order:s1", "effect"), ("order:a1", "unknown")] {
            assert_eq!(kept(r, id), state, "{way}: {id}");
        }
    };
    let mut r = Rig::new(1);
    let seq = busy(&mut r);
    ended(&mut r);
    after(&r, "died");
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);

    let mut r = Rig::new(1);
    let seq = busy(&mut r);
    r.give(vec![close(1)]);
    after(&r, "closed");
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    ended(&mut r);
    assert_eq!(kept(&r, "close:c1"), "effect");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        busy(&mut r);
        // And what start 1 was given and had not begun when it went: a stop, an answer and a
        // close of its own, to do.
        let make = |id: &str, kind, what, order_no| EntryWrite::Make { id: id.into(), kind, what, order_no, no: 0, void: false, at: "t".into() };
        let tx = Tx {
            rows: vec![],
            entries: vec![
                make("order:s2", EntryKind::Stop, json!({"stop": {"generation": 1, "turn": 1}}), 200),
                make("order:a2", EntryKind::Answer, json!({"answer": {"generation": 1, "request": 3, "answer": {"option": "accept"}}}), 300),
                make("close:c1", EntryKind::Close, json!({"close": {"generation": 1}}), 100),
            ],
        };
        r.writer.commit(&tx).unwrap();
    }
    let mut r = Rig::on(&path, 2);
    r.step(Input::Connected);
    after(&r, "a new start");
    assert_eq!(kept(&r, "order:s2"), "not_done:turn_ended");
    assert_eq!(kept(&r, "order:a2"), "not_done:request_ended");
    assert_eq!(kept(&r, "close:c1"), "effect");
}

// ---- a message (sidecar.md 4.4; delivery.md section 5) ----------------------------------

/// N4.
#[test]
fn a_message_takes_effect_at_the_models_first_output_not_at_its_echo() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    assert_eq!(r.states(M1), vec!["begun"]);
    r.clear();
    r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    assert_eq!(r.states(M1), vec!["effect"]);
    // In the transaction of the output that is its evidence.
    let end = commit_of(&r, |w| matches!(w, EntryWrite::End { id, .. } if id == M1)).unwrap();
    let Effect::Commit(tx) = &r.effects[end] else { unreachable!() };
    assert!(tx.rows.iter().any(|x| x.kind == "message" && x.body["text"] == "hi"), "{tx:?}");
    r.harness(json!({"t": "output", "turn": "h1", "text": "more"}));
    assert_eq!(r.states(M1), vec!["effect"]);
    assert_eq!(r.kept(M1), Some(("effect".into(), Some(1), Some(1))));
}

/// N5.
#[test]
fn a_turn_that_ends_without_output_ends_its_message_no_output() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.states(M1), vec!["begun", "not_done:no_output"]);
    assert_eq!(r.turn_ends().len(), 1);
    assert_eq!(last_state(&r), Some(Live::Idle));
}

/// 5.2: what ends a message is of the harness turn its prompt is in, the one its own frames
/// name. The output, the end and the "cannot be used now" of another harness turn of the
/// span leave it begun; the same of its own turn end it. Red: any of the three of another
/// harness turn taken for the message's.
#[test]
fn only_the_message_s_own_harness_turn_ends_it() {
    for what in ["output", "ended", "unusable"] {
        let of = |h: &str| match what {
            "output" => json!({"t": "output", "turn": h, "text": "hi"}),
            "ended" => json!({"t": "ended", "turn": h, "how": "completed"}),
            _ => json!({"t": "unusable", "reason": "quota", "turn": h}),
        };
        let mut r = Rig::new(1);
        r.up();
        r.give(vec![prompt(M1, 1, "quick")]);
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
        r.harness(json!({"t": "started", "turn": "h2"}));
        r.harness(of("h2"));
        assert_eq!(r.states(M1), vec!["begun"], "{what} of h2");
        r.harness(of("h1"));
        let end = match what {
            "output" => "effect",
            "ended" => "not_done:no_output",
            _ => "todo",
        };
        assert_eq!(r.states(M1), vec!["begun", end], "{what} of h1");
    }
}

#[test]
fn an_error_to_the_write_is_refused() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "refuse"), prompt(M2, 2, "quick")]);
    r.harness(json!({"t": "refused", "id": M1, "error": "busy"}));
    assert_eq!(r.states(M1), vec!["begun", "not_done:refused"]);
    assert!(rows_of(&r, false).iter().any(|x| x.kind == "notice" && x.body["text"] == "busy" && x.body["level"] == "error"));
    let ends = r.turn_ends();
    assert!(matches!(&ends[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Finished, .. }]), "{ends:?}");
    // A refusal holds back nothing after it.
    assert_eq!(prompts(&r), vec![M1, M2]);
    // A refusal of an entry that is not the message begun is a log line.
    r.harness(json!({"t": "refused", "id": M1, "error": "again"}));
    assert_eq!(r.states(M1), vec!["begun", "not_done:refused"]);
}

// ---- a stop (sidecar.md 4.5; delivery.md section 5) -------------------------------------

#[test]
fn a_stop_waits_until_the_harness_names_the_turn() {
    // A message begun, its harness turn not named yet (decision 137): the span runs and
    // there is nothing to interrupt.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "late")]);
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(r.states("order:s1"), vec!["todo"]);
    assert!(stop_lines(&r).is_empty());
    r.harness(json!({"t": "started", "turn": "h1"}));
    assert_eq!(r.states("order:s1"), vec!["todo", "begun"]);
    assert_eq!(stop_lines(&r), vec![("h1".to_owned(), Some("order:s1".to_owned()))]);
    assert_eq!(r.kept("order:s1"), Some(("begun".into(), Some(1), Some(1))));
}

#[test]
fn a_stop_takes_effect_when_the_interrupt_is_written() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(r.states("order:s1"), vec!["begun"]);
    r.wrote("order:s1");
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Interrupted, .. }]), "{:?}", r.turn_ends());
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
    // With no word of the write, at its turn's end at the latest, whatever ended it.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![stop("order:s1", 1, 1)]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { how: TurnHow::Finished, .. }]));
}

/// delivery.md section 5: a stop is `effect` "once begun, the first of two: the interrupt's
/// write is done, or the turn has ended"; row 25: the second stop is `effect` at once "when
/// the first's interrupt was written". Before that it joins the first's write: begun, no
/// second interrupt, settled by the same evidence.
#[test]
fn a_second_stop_of_a_turn_joins_the_first_s_interrupt() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![stop("order:s1", 1, 1)]);
    r.give(vec![stop("order:s2", 1, 1)]);
    assert_eq!(r.states("order:s2"), vec!["begun"], "the first's interrupt is not written yet");
    assert_eq!(r.kept("order:s2"), Some(("begun".into(), Some(1), Some(1))));
    assert_eq!(stop_lines(&r).len(), 1);
    r.wrote("order:s1");
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
    assert_eq!(r.states("order:s2"), vec!["begun", "effect"]);
    r.give(vec![stop("order:s3", 1, 1)]);
    assert_eq!(r.states("order:s3"), vec!["effect"]);
    assert_eq!(stop_lines(&r).len(), 1);
    // The turn's end, before the write is done, is the evidence of both.
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![stop("order:s1", 1, 1)]);
    r.give(vec![stop("order:s2", 1, 1)]);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
    assert_eq!(r.states("order:s2"), vec!["begun", "effect"]);
    assert_eq!(stop_lines(&r).len(), 1);
}

#[test]
fn a_stop_of_a_turn_that_ended_is_not_done() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    runs(&mut r, "h1", M1);
    r.give(vec![stop("order:s1", 1, 1), stop("order:s2", 1, 2)]);
    assert_eq!(r.states("order:s1"), vec!["not_done:turn_ended"]);
    assert_eq!(r.states("order:s2"), vec!["not_done:turn_ended"]);
    // No harness up: the same.
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(r.states("order:s1"), vec!["not_done:turn_ended"]);
    assert!(r.written.is_empty());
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
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(stop_lines(&r), vec![("h2".to_owned(), Some("order:s1".to_owned()))]);
    // h1's end said again: h2 still runs, the stop is begun.
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(r.states("order:s1"), vec!["begun"]);
    r.harness(json!({"t": "ended", "turn": "h2", "how": "interrupted"}));
    assert_eq!(r.states("order:s1"), vec!["begun", "effect"]);
}

// ---- an answer (sidecar.md 5.5, 14.1.3 rule E) ------------------------------------------

/// K1: each cell of the answer's table and of the request's, each through the real core.
#[test]
fn k1_each_word_moves_its_own_record_in_each_condition() {
    // `Written`, no reply to come: `effect`, `answered`. The harness's id (7) and the
    // adapter's number (1) differ.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    assert_eq!(answer_line(&r, "order:a1").map(|v| (v["req"].clone(), v["instance"].clone())), Some((json!(7), json!(1))));
    assert!(settled_of(&r, seq).is_empty());
    r.wrote("order:a1");
    assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
    // Then every word of it: nothing.
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    r.wrote("order:a1");
    assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);

    // `Written`, a reply to come: nothing; `Resolved`: `effect`, `answered`.
    let mut r = Rig::of(1, with(|a| a.replies = true));
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    r.wrote("order:a1");
    assert_eq!(r.states("order:a1"), vec!["begun"]);
    assert!(settled_of(&r, seq).is_empty());
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);

    // `AnswerRefused`: `refused`, `withdrawn`; then nothing moves either.
    let mut r = Rig::of(1, with(|a| a.replies = true));
    r.up();
    let seq = asks(&mut r, 7, None);
    r.give(vec![answer("order:a1", 1, seq, "decline")]);
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    assert_eq!(r.states("order:a1"), vec!["begun", "not_done:refused"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    r.harness(json!({"t": "resolved", "req": 7}));
    r.wrote("order:a1");
    assert_eq!(r.states("order:a1"), vec!["begun", "not_done:refused"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);

    // `Resolved` with no answer begun: `withdrawn`. A word about an answer of an open
    // request with no answer begun: nothing.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 8, Some("h1"));
    r.harness(json!({"t": "answer_refused", "instance": 2}));
    assert!(settled_of(&r, b).is_empty());
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, a), vec![Settled::Withdrawn]);

    // The harness's death: open with no answer, `gone`; open with an answer begun, `gone`,
    // and the answer `unknown`.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 8, Some("h1"));
    r.give(vec![answer("order:b", 1, b, "accept")]);
    ended(&mut r);
    assert_eq!(settled_of(&r, a), vec![Settled::Gone]);
    assert_eq!(settled_of(&r, b), vec![Settled::Gone]);
    assert_eq!(r.states("order:b"), vec!["begun", "unknown"]);
}

/// K2: an answer is settled when its write is done, whatever comes after.
#[test]
fn k2_an_answer_is_settled_when_its_write_is_done_whatever_comes_after() {
    for how in ["completed", "interrupted"] {
        let mut r = Rig::new(1);
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        let seq = asks(&mut r, 7, Some("h1"));
        assert_eq!(last_state(&r), Some(Live::Blocked));
        // The mark alone: begun, committed; the write among the effects; the request open.
        r.clear();
        r.give(vec![answer("order:a1", 1, seq, "decline")]);
        assert_eq!(r.states("order:a1"), vec!["begun"], "{how}");
        assert!(answer_line(&r, "order:a1").is_some(), "{how}");
        assert!(settled_of(&r, seq).is_empty(), "{how}");
        assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::State { .. } | ToDaemon::PendingSettled { .. })), "{how}: {:?}", r.sent);
        // An item of the turn completes before the write is done: nothing of either.
        r.harness(json!({"t": "output", "turn": "h1", "text": "item"}));
        assert_eq!(r.states("order:a1"), vec!["begun"], "{how}");
        assert!(settled_of(&r, seq).is_empty(), "{how}");
        // The write done: `effect`, one `settled` row, `answered`; the hold is released.
        r.clear();
        r.wrote("order:a1");
        assert_eq!(r.states("order:a1"), vec!["effect"], "{how}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Answered], "{how}");
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Answered, .. })), "{how}");
        assert_eq!(last_state(&r), Some(Live::Working), "{how}");
        // The turn's end, however it ended: idle; nothing of the answer or its request.
        r.harness(json!({"t": "ended", "turn": "h1", "how": how}));
        assert_eq!(r.turn_ends().len(), 1, "{how}");
        assert_eq!(last_state(&r), Some(Live::Idle), "{how}");
        r.harness(json!({"t": "resolved", "req": 7}));
        assert_eq!(r.states("order:a1"), vec!["effect"], "{how}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Answered], "{how}");
    }
}

/// K3: the mark and no more, until the harness's death.
#[test]
fn k3_the_mark_alone_until_the_harness_dies_is_unknown() {
    for way in ["broken input", "no word", "a call with no reply"] {
        let mut r = Rig::of(1, with(|a| a.replies = way == "a call with no reply"));
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        let seq = asks(&mut r, 7, Some("h1"));
        r.give(vec![answer("order:a1", 1, seq, "accept")]);
        match way {
            "broken input" => {
                r.step(Input::InputBroken { reason: "EPIPE".into() });
            }
            "no word" => {}
            _ => {
                r.wrote("order:a1");
                r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
            }
        }
        r.harness(json!({"t": "say", "text": "later"}));
        assert_eq!(r.states("order:a1"), vec!["begun"], "{way}");
        assert!(settled_of(&r, seq).is_empty(), "{way}");
        ended(&mut r);
        assert_eq!(r.states("order:a1"), vec!["begun", "unknown"], "{way}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Gone], "{way}");
    }
}

/// K4: nothing moves what is settled.
/// The harness's own ids go into the sidecar's log quoted: an id with a line break in it
/// writes no second line. Red: the ids written whole.
#[test]
fn a_harness_s_ids_are_logged_quoted() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "ended", "turn": "h9\nforged", "how": "finished"}));
    r.harness(json!({"t": "echo", "id": "p9\nforged", "turn": "h1"}));
    let logs: Vec<&String> = r.effects.iter().filter_map(|e| match e { Effect::Log(t) => Some(t), _ => None }).collect();
    let ours: Vec<&&String> = logs.iter().filter(|t| t.contains("forged")).collect();
    assert_eq!(ours.len(), 2, "{logs:?}");
    assert!(ours.iter().all(|t| !t.contains('\n') && t.contains("\\nforged")), "{ours:?}");
}

#[test]
fn k4_nothing_moves_what_is_settled() {
    // An answer settled by its write; then a `resolved` and a refusal of its number.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    r.wrote("order:a1");
    let logs = r.effects.iter().filter(|e| matches!(e, Effect::Log(_))).count();
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "answer_refused", "instance": 1}));
    assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::Log(_))).count(), logs + 2, "each later word is a log line");

    // A request nobody answered, `resolved` twice.
    let mut r = Rig::new(1);
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.harness(json!({"t": "resolved", "req": 7}));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);

    // An answer `unknown` by a close; then a `resolved` of its request while the harness's
    // lines are still read: it stays `unknown`, its request `gone`.
    let mut r = Rig::of(1, with(|a| a.replies = true));
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    r.give(vec![close(1)]);
    assert_eq!(r.states("order:a1"), vec!["begun", "unknown"]);
    r.harness(json!({"t": "resolved", "req": 7}));
    r.wrote("order:a1");
    ended_with(&mut r, Duration::from_secs(5));
    assert_eq!(r.states("order:a1"), vec!["begun", "unknown"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    assert_eq!(kept(&r, "order:a1"), "unknown");
}

/// K5: a word moves the record of its own number and no other.
#[test]
fn k5_a_word_moves_the_record_of_its_own_number_and_no_other() {
    // Two open at once, answered in reverse order, each write then done.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 8, Some("h1"));
    r.give(vec![answer("order:b", 1, b, "decline")]);
    r.give(vec![answer("order:a", 1, a, "accept")]);
    assert_eq!(answer_line(&r, "order:b").map(|v| (v["req"].clone(), v["instance"].clone(), v["payload"].clone())), Some((json!(8), json!(2), json!("decline"))));
    assert_eq!(answer_line(&r, "order:a").map(|v| (v["req"].clone(), v["instance"].clone(), v["payload"].clone())), Some((json!(7), json!(1), json!("accept"))));
    r.wrote("order:a");
    assert_eq!(r.states("order:a"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, a), vec![Settled::Answered]);
    assert_eq!(r.states("order:b"), vec!["begun"]);
    assert!(settled_of(&r, b).is_empty());
    r.wrote("order:b");
    assert_eq!(settled_of(&r, b), vec![Settled::Answered]);

    // The same harness's id again: A (7) is answered and resolved; B opens with 7 and
    // nobody answers it; a `resolved` of 7 names B alone.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a", 1, a, "accept")]);
    r.wrote("order:a");
    r.harness(json!({"t": "resolved", "req": 7}));
    let b = asks(&mut r, 7, Some("h1"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, a), vec![Settled::Answered]);
    assert_eq!(settled_of(&r, b), vec![Settled::Withdrawn]);

    // Two of one id that both await a reply: no answer line for either, never begun, each
    // `not_done`, `cannot_read` at once; at the death both are `gone`, no answer `unknown`.
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    let b = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:b", 1, b, "accept")]);
    r.give(vec![answer("order:a", 1, a, "accept")]);
    r.give(vec![answer("order:b2", 1, b, "decline")]);
    assert!(r.written.iter().all(|(v, _)| v["t"] != "answer"));
    r.harness(json!({"t": "resolved", "req": 7}));
    assert!(settled_of(&r, a).is_empty() && settled_of(&r, b).is_empty());
    assert_eq!(last_state(&r), Some(Live::Blocked));
    ended(&mut r);
    assert_eq!(settled_of(&r, a), vec![Settled::Gone]);
    assert_eq!(settled_of(&r, b), vec![Settled::Gone]);
    for x in ["order:b", "order:a", "order:b2"] {
        assert_eq!(r.states(x), vec!["not_done:cannot_read"], "{x}");
    }
}

#[test]
fn a_second_answer_is_request_ended() {
    let mut r = Rig::of(1, with(|a| a.replies = true));
    r.up();
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    r.give(vec![answer("order:a2", 1, seq, "decline")]);
    assert_eq!(r.states("order:a2"), vec!["not_done:request_ended"]);
    assert_eq!(r.written.iter().filter(|(v, _)| v["t"] == "answer").count(), 1);
    // And once the request is settled.
    r.harness(json!({"t": "resolved", "req": 7}));
    r.give(vec![answer("order:a3", 1, seq, "decline")]);
    assert_eq!(r.states("order:a3"), vec!["not_done:request_ended"]);
}

/// The adapter cannot address the answer (a reply of its id could not name one call, A10):
/// `cannot_read`, never begun, the request left open.
#[test]
fn an_answer_the_adapter_cannot_address_is_cannot_read() {
    let mut r = Rig::new(1);
    r.up();
    let a = asks(&mut r, 7, Some("h1"));
    asks(&mut r, 7, Some("h1"));
    r.clear();
    r.give(vec![answer("order:a1", 1, a, "accept")]);
    assert_eq!(r.states("order:a1"), vec!["not_done:cannot_read"]);
    assert!(commit_of(&r, |w| matches!(w, EntryWrite::Begin { .. })).is_none());
    assert!(r.written.is_empty());
    assert!(settled_of(&r, a).is_empty());
}

#[test]
fn an_answer_to_a_request_that_ended_ends_request_ended_whatever_its_shape() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "request", "req": 4, "kind": "question", "form": {"questions": []}}));
    let seq = opened(&r);
    r.harness(json!({"t": "resolved", "req": 4}));
    r.give(vec![given("order:f1", "answer", json!({"answer": {"generation": 1, "request": seq, "answer": {"q1": ["main"]}}}), 300, 0)]);
    assert_eq!(r.states("order:f1"), vec!["not_done:request_ended"]);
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
    assert_eq!(added.pending.offer, workriver_sidecar::protocol::Offer::Form(form.clone()));
    // The answer is handed to the adapter whole, unparsed.
    let answer = json!({"form": {"branch": "main", "x-later": [true]}, "extra": 1});
    r.give(vec![given("order:f1", "answer", json!({"answer": {"generation": 1, "request": added.seq, "answer": answer}}), 300, 0)]);
    assert!(r.written.iter().any(|(v, e)| v["t"] == "answer" && v["payload"] == answer && e.as_deref() == Some("order:f1")), "{:?}", r.written);
}

// ---- a close (sidecar.md 6.1; delivery.md section 5) ------------------------------------

#[test]
fn a_close_begins_at_once_and_starts_no_harness() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(h)] if h.state.is_none() && h.session.is_none()));
    r.give(vec![close(1), prompt(M1, 1, "quick")]);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    assert_eq!(r.states("close:c1"), vec!["begun"]);
    assert_eq!(r.kept("close:c1"), Some(("begun".into(), Some(1), Some(0))));
    // No harness, and still one path: what this start's markers find is ended (6.1), and
    // `closed` waits for that end.
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert!(!rows_of(&r, false).iter().any(|x| x.kind == "closed"));
    ended_with(&mut r, Duration::from_secs(5));
    // `closed` is written; the exit waits for `events`, so that it is also reported.
    assert_eq!(r.exited, None);
    r.frame(FromDaemon::Events { after: 0 });
    assert_eq!(r.exited, Some(0));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
    assert_eq!(r.states("close:c1"), vec!["begun", "effect"]);
    // The message to do stays to do: the agent's next start has it (R7).
    assert_eq!(kept(&r, M1), "todo");
}

#[test]
fn a_close_acts_when_read_mid_turn() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "hold")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.clear();
    r.give(vec![close(1), prompt(M2, 2, "quick")]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert_eq!(r.states(M1), vec!["unknown"]);
    assert_eq!(r.states(M2), vec!["todo"]);
    // The harness still talks while it ends: recorded, and nothing written to it.
    r.harness(json!({"t": "strange", "req": 9, "method": "x"}));
    r.give(vec![stop("order:o1", 1, 1)]);
    assert_eq!(r.states("order:o1"), vec!["not_done:turn_ended"]);
    assert!(r.written.is_empty(), "{:?}", r.written);
    ended_with(&mut r, Duration::from_secs(5));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
    assert_eq!(r.exited, Some(0));
    assert_eq!(writes_after_close(&r), 0);
    assert_eq!(kept(&r, "close:c1"), "effect");
}

#[test]
fn a_second_close_ends_as_the_first() {
    let other = given("close:c1b", "close", json!({"close": {"generation": 1}}), 100, 1);
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![close(1)]);
    r.give(vec![other.clone()]);
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::EndHarness { .. })).count(), 1);
    assert_eq!(r.states("close:c1b"), vec!["begun"]);
    ended_with(&mut r, Duration::from_secs(5));
    assert_eq!(r.states("close:c1"), vec!["begun", "effect"]);
    assert_eq!(r.states("close:c1b"), vec!["begun", "effect"]);
    // Both in one `give`.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![close(1), other]);
    ended_with(&mut r, Duration::from_secs(5));
    assert_eq!(kept(&r, "close:c1"), "effect");
    assert_eq!(kept(&r, "close:c1b"), "effect");
}

#[test]
fn a_close_of_a_start_that_is_over_is_effect() {
    let mut r = Rig::new(2);
    r.step(Input::Connected);
    r.give(vec![close(1)]);
    assert_eq!(r.states("close:c1"), vec!["effect"]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. } | Effect::Fence)));
}

/// The settling function at the next start (delivery.md section 5): a close of the start
/// that is over, begun when its sidecar was killed, ends `effect` (what it asks is so).
#[test]
fn a_begun_close_of_a_start_that_is_over_is_effect_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.give(vec![close(1)]);
        assert_eq!(kept(&r, "close:c1"), "begun");
        // The sidecar is killed: nothing more of it.
    }
    let mut r = Rig::on(&path, 2);
    r.step(Input::Connected);
    assert_eq!(kept(&r, "close:c1"), "effect");
}

/// The look runs at the end of every step, the last too (delivery.md section 5): a stop to
/// do when the harness process goes names a turn that cannot run any more, and ends
/// `not_done`, `turn_ended`, in that step, though the sidecar exits at once.
#[test]
fn a_stop_to_do_when_the_harness_dies_ends_not_done_in_that_step() {
    let mut r = Rig::new(1);
    r.up();
    // A message begun whose harness turn is not named yet: the stop of its span waits.
    r.give(vec![prompt(M1, 1, "late")]);
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(r.states("order:s1"), vec!["todo"]);
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::ZERO, leader_gone: true });
    assert_eq!(r.exited, Some(0), "nothing left of the forced end's time: it exits in that step");
    assert_eq!(kept(&r, "order:s1"), "not_done:turn_ended");
    assert_eq!(r.states("order:s1"), vec!["todo", "not_done:turn_ended"]);
    assert_eq!(kept(&r, M1), "unknown");
}

#[test]
fn a_close_fences_the_harness_before_anything_of_it_is_committed() {
    for by in ["daemon", "hand", "refusal"] {
        let mut r = Rig::new(1);
        r.up();
        r.give(vec![prompt(M1, 1, &"b".repeat(100_000))]);
        r.clear();
        match by {
            "daemon" => {
                r.give(vec![close(1)]);
            }
            "hand" => {
                r.step(Input::Signal);
            }
            _ => {
                r.frame(FromDaemon::Refused { reason: "protocol".into() });
            }
        }
        let fence = r.effects.iter().position(|e| matches!(e, Effect::Fence)).unwrap_or_else(|| panic!("{by}: no fence: {:?}", r.effects));
        // The close's own entry, made by its `give`, may be committed before it: nothing of
        // the close itself (its `begun`, the settling) is.
        let first = r.effects.iter().position(|e| matches!(e, Effect::Commit(tx) if !tx.entries.iter().all(|w| matches!(w, EntryWrite::Make { .. })))).expect("a commit");
        let end = r.effects.iter().position(|e| matches!(e, Effect::EndHarness { .. })).expect("the end");
        assert!(fence < first && first < end, "{by}: {:?}", r.effects);
        assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::Fence)).count(), 1, "{by}");
    }
}

#[test]
fn a_close_by_hand_reports_closed() {
    let mut r = Rig::new(1);
    r.up();
    r.step(Input::Signal);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    ended_with(&mut r, Duration::from_secs(5));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Closed { .. })));
}

#[test]
fn a_request_that_comes_during_a_close_is_settled_before_closed() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![close(1)]);
    r.harness(json!({"t": "request", "req": 7, "kind": "command", "options": ["accept"]}));
    ended_with(&mut r, Duration::from_secs(5));
    let added = r.sent.iter().position(|f| matches!(f, ToDaemon::PendingAdded(_))).unwrap();
    let settled = r.sent.iter().position(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Gone, .. })).unwrap();
    let closed = r.sent.iter().position(|f| matches!(f, ToDaemon::Closed { .. })).unwrap();
    assert!(added < settled && settled < closed);
    assert!(!r.written.iter().any(|(v, _)| v["t"] == "answer"));
}

#[test]
fn a_group_that_could_not_be_listed_is_said_so_beside_the_close() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![close(1)]);
    r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: true, left: Duration::from_secs(4), leader_gone: true });
    let rows = rows_of(&r, false);
    let closed = rows.iter().position(|x| x.kind == "closed").unwrap();
    assert!(rows[..closed].iter().any(|x| x.kind == "notice" && x.body["show"] == true && x.body["level"] == "warning"), "{rows:?}");
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Notice { .. })));
}

// ---- cannot be used now (sidecar.md 8.2; delivery.md section 5) -------------------------

/// The ask lines written.
fn asked(r: &Rig) -> usize {
    r.written.iter().filter(|(v, _)| v["t"] == "ask").count()
}

fn minutes(r: &Rig) -> usize {
    r.effects.iter().filter(|e| matches!(e, Effect::SetTimer(Timer::Minute, d) if *d == MINUTE)).count()
}

/// N6.
#[test]
fn a_turn_that_failed_unusable_puts_its_message_back() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.clear();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1", "text": "usage limit"}));
    assert_eq!(r.states(M1), vec!["todo"]);
    assert_eq!(r.kept(M1), Some(("todo".into(), None, None)));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    assert_eq!(r.states(M1), vec!["todo"], "the turn's end ends nothing more");
    let unusable = r.sent.iter().position(|f| matches!(f, ToDaemon::Unusable { .. })).unwrap();
    let end = r.sent.iter().position(|f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    assert!(unusable < end);
    assert_eq!(last_state(&r), Some(Live::Idle), "idle, with the note beside it (4.5)");
    assert_eq!(minutes(&r), 1);
    // `hello` says both while it stands.
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.unusable.as_deref() == Some("quota") && h.state == Some(Live::Idle)));
    r.give(vec![prompt(M1, 1, "quick")]);
    r.frame(FromDaemon::Events { after: 0 });
    // The same reason again while it stands is no news.
    let rows = rows_of(&r, false).iter().filter(|x| x.kind == "unusable").count();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    assert_eq!(rows_of(&r, false).iter().filter(|x| x.kind == "unusable").count(), rows);
    // Usable: the message is begun again.
    r.harness(json!({"t": "usable"}));
    assert_eq!(r.prompt_writes(M1), 1, "written again since the note");
    assert_eq!(r.kept(M1), Some(("begun".into(), Some(1), Some(2))));
}

/// 8.2: the same reason again while the note stands is no news; another takes its place and
/// is stated, and it is the one asked for.
#[test]
fn an_unusable_of_another_reason_while_the_note_stands_is_stated_again() {
    let mut r = Rig::of(1, with(|a| a.reads = true));
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.harness(json!({"t": "unusable", "reason": "sign_in", "turn": "h0", "text": "expired"}));
    let stated: Vec<(&str, Option<&str>)> = r.sent.iter().filter_map(|f| match f { ToDaemon::Unusable { reason, text, .. } => Some((reason.as_str(), text.as_deref())), _ => None }).collect();
    assert_eq!(stated, [("quota", None), ("sign_in", Some("expired"))]);
    assert_eq!(rows_of(&r, false).iter().filter(|x| x.kind == "unusable").count(), 2);
    r.give(vec![prompt(M1, 1, "one")]);
    assert_eq!(r.written.iter().filter(|(v, _)| v["t"] == "ask").map(|(v, _)| v["reason"].clone()).collect::<Vec<_>>(), [json!("sign_in")]);
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Hello(h)) if h.unusable.as_deref() == Some("sign_in")));
}

/// 4.5: the note is beside the state and holds none back. A request outside a turn blocks, its
/// end leaves the agent idle, and the next one blocks again, with the note and without it.
/// Red: no `blocked` for the second while the note stands.
#[test]
fn a_second_request_blocks_again_while_the_note_stands() {
    for note in [false, true] {
        let mut r = Rig::new(1);
        r.up();
        r.harness(json!({"t": "started", "turn": "h1"}));
        asks(&mut r, 7, None);
        if note {
            r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
        }
        r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
        r.harness(json!({"t": "resolved", "req": 7}));
        asks(&mut r, 8, None);
        let states: Vec<Live> = r.sent.iter().filter_map(|f| match f { ToDaemon::State { state, .. } => Some(*state), _ => None }).collect();
        assert_eq!(states, [Live::Idle, Live::Working, Live::Blocked, Live::Idle, Live::Blocked], "the note: {note}");
    }
}

/// 8.2: a try is made only when the agent is free but for the note. A message that arrives
/// while a turn runs, or a request the harness waits on is open, is not tried then; the
/// minute after tries it.
#[test]
fn a_try_waits_until_the_agent_is_free_but_for_the_note() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    // A turn the harness runs by itself.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![prompt(M1, 1, "one")]);
    assert!(prompts(&r).is_empty(), "tried while a turn runs");
    r.step(Input::Timer(Timer::Minute));
    assert!(prompts(&r).is_empty(), "tried at the minute while a turn runs");
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    // A request the harness waits on.
    let seq = asks(&mut r, 7, None);
    r.step(Input::Timer(Timer::Minute));
    assert!(prompts(&r).is_empty(), "tried while a request it waits on is open");
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    assert!(prompts(&r).is_empty(), "only the minute or an arrival tries");
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(prompts(&r), vec![M1]);
    assert_eq!(r.states(M1), vec!["todo", "begun"]);
}

/// R3 (delivery.md section 8, "a take-back, and the entry is to do"): an entry that is to do
/// and whose message is void ends `taken_back`, however it came to be so: taken back while
/// begun and then put back, or put back and then taken back. It is never begun again.
#[test]
fn a_void_message_put_back_ends_taken_back_and_is_never_begun_again() {
    // Taken back while begun (nothing changes then), then put back.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.give(vec![Given { void: true, ..prompt(M1, 1, "quick") }]);
    assert_eq!(kept(&r, M1), "begun", "a take-back of what was begun changes nothing");
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    assert_eq!(r.states(M1).last().map(String::as_str), Some("taken_back"));
    assert_eq!(kept(&r, M1), "taken_back");
    r.step(Input::Timer(Timer::Minute));
    r.harness(json!({"t": "usable"}));
    assert_eq!(r.prompt_writes(M1), 1, "written once, before the take-back; never again");

    // Put back, then taken back while to do.
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    assert_eq!(kept(&r, M1), "todo");
    r.give(vec![Given { void: true, ..prompt(M1, 1, "quick") }]);
    assert_eq!(r.states(M1).last().map(String::as_str), Some("taken_back"));
    assert_eq!(kept(&r, M1), "taken_back");
    r.step(Input::Timer(Timer::Minute));
    r.harness(json!({"t": "usable"}));
    assert_eq!(r.prompt_writes(M1), 1);
}

/// N7.
#[test]
fn the_minute_asks_only_while_a_message_is_to_do() {
    let mut r = Rig::of(1, with(|a| a.reads = true));
    r.up();
    r.harness(json!({"t": "unusable", "reason": "sign_in", "turn": "h0"}));
    assert_eq!(minutes(&r), 1);
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(asked(&r), 0, "no message to do");
    assert_eq!(minutes(&r), 2, "the minute goes on while the note stands");
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(asked(&r), 1);
    assert_eq!(r.written.iter().find(|(v, _)| v["t"] == "ask").unwrap().0["reason"], "sign_in");
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(asked(&r), 2);
    assert_eq!(r.prompt_writes(M1), 0, "an adapter with a read is asked, never tried");
    r.harness(json!({"t": "usable"}));
    assert_eq!(r.prompt_writes(M1), 1);
    let set = minutes(&r);
    r.step(Input::Timer(Timer::Minute));
    assert_eq!((asked(&r), minutes(&r)), (2, set), "no note: nothing, and no next minute");
}

/// 2.3, 4.1: the launch row records the harness's process as the host spawned it; the host
/// gives the spawn before any line of the harness, so a harness up with no spawn observed is
/// a fault of ours, never a launch of pid 0. Red: `up` committed with made-up ids.
#[test]
#[should_panic(expected = "the harness's spawn is observed before it is up")]
fn up_before_the_spawn_is_observed_is_a_fault() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
}

/// N8.
#[test]
fn where_the_adapter_has_no_read_the_first_message_is_tried() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.give(vec![prompt(M2, 2, "two"), prompt(M1, 1, "one")]);
    // Tried at once, the note standing: begun and written, the first by its numbers.
    assert_eq!(prompts(&r), vec![M1]);
    assert_eq!(r.states(M1), vec!["begun"]);
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Usable { .. })));
    // It fails the same way: back to do, and the minute tries it again.
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    assert_eq!(r.states(M1), vec!["begun", "todo"]);
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(prompts(&r), vec![M1, M1]);
    // The model's first output in a try ends the note.
    r.harness(json!({"t": "started", "turn": "h2"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h2"}));
    r.harness(json!({"t": "output", "turn": "h2", "text": "hi"}));
    assert_eq!(r.states(M1).last().map(String::as_str), Some("effect"));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Usable { .. })));
    r.harness(json!({"t": "ended", "turn": "h2", "how": "completed"}));
    assert_eq!(prompts(&r), vec![M1, M1, M2]);
}

/// N9.
#[test]
fn asked_or_tried_at_the_minute_and_at_a_messages_arrival_only() {
    let mut r = Rig::of(1, with(|a| a.reads = true));
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.give(vec![prompt(M1, 1, "one")]);
    assert_eq!(asked(&r), 1, "an arrival");
    // Nothing else asks: output, a repeat of what it has, a stop, a request, a `give`.
    r.harness(json!({"t": "say", "text": "x"}));
    r.give(vec![prompt(M1, 1, "one")]);
    r.give(vec![stop("order:s1", 1, 1)]);
    r.give(vec![]);
    asks(&mut r, 7, None);
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(asked(&r), 1);
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(asked(&r), 2, "the minute");
    r.give(vec![prompt(M2, 2, "two")]);
    assert_eq!(asked(&r), 3, "another arrival");
    // One timer at a time.
    assert_eq!(minutes(&r), 2);
}

#[test]
fn a_stop_an_answer_and_a_close_act_while_the_note_stands() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    r.give(vec![stop("order:s1", 1, 1), answer("order:a1", 1, seq, "accept")]);
    assert_eq!(r.states("order:s1"), vec!["begun"]);
    assert_eq!(r.states("order:a1"), vec!["begun"]);
    r.give(vec![close(1)]);
    assert_eq!(r.states("close:c1"), vec!["begun"]);
}

#[test]
fn usable_while_idle_says_usable_then_idle_again() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.clear();
    r.harness(json!({"t": "usable"}));
    let usable = r.sent.iter().position(|f| matches!(f, ToDaemon::Usable { .. })).expect("usable is stated");
    let idle = r.sent.iter().position(|f| matches!(f, ToDaemon::State { state: Live::Idle, .. })).expect("idle is said again");
    assert!(usable < idle, "{:?}", r.sent);
    // Usable again with no note: nothing is stated.
    r.clear();
    r.harness(json!({"t": "usable"}));
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Usable { .. })), "{:?}", r.sent);
}

// ---- the connection (sidecar.md 3.2 to 3.5) ---------------------------------------------

#[test]
fn the_harness_starts_only_after_the_first_give() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))));
    r.give(vec![]);
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::StartHarness(_))).count(), 1);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
    r.give(vec![]);
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::StartHarness(_))).count(), 1);
    // The first state after "up" carries the session, the model and the version.
    let first = r.sent.iter().find(|f| matches!(f, ToDaemon::State { .. })).unwrap();
    assert!(matches!(first, ToDaemon::State { state: Live::Idle, session: Some(_), runs_model: Some(_), runs_version: Some(_), .. }));
}

#[test]
fn a_connection_that_has_not_read_its_give_acts_on_nothing() {
    // A connection is bound when its own first `give` was read, not when its transport is
    // up (sidecar.md 3.4).
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.clear();
    r.frame(FromDaemon::Events { after: 0 });
    assert!(r.written.is_empty() && r.sent.is_empty(), "{:?} {:?}", r.written, r.sent);
    // Its `give` binds it.
    r.give(vec![stop("order:s1", 1, 1)]);
    assert_eq!(r.states("order:s1"), vec!["begun"]);
}

#[test]
fn a_sidecar_that_is_not_bound_acts_on_no_delivery() {
    // sidecar.md 3.2: a refused sidecar has no binding; a `give` on the refused connection
    // itself binds nothing either.
    let mut r = Rig::new(1);
    r.up();
    r.frame(FromDaemon::Refused { reason: "older".into() });
    r.clear();
    r.give(vec![prompt(M1, 1, "quick")]);
    assert!(r.written.is_empty(), "{:?}", r.written);
    assert!(r.sent.is_empty(), "{:?}", r.sent);
    assert_eq!(r.kept(M1), None);
}

#[test]
fn a_refusal_closes_at_once() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "hold")]);
    r.frame(FromDaemon::Refused { reason: "protocol".into() });
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Disconnected);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Reconnect(Retry::Never))));
    ended_with(&mut r, Duration::from_secs(5));
    assert_eq!(r.exited, Some(0));
    assert_eq!(kept(&r, M1), "unknown");
    let rd = Reader::open(&r.path).unwrap();
    assert!(rd.page(workriver_sidecar::file::Page::End, 10).unwrap().items.iter().any(|i| i.row().is_some_and(|row| row.kind == "closed")));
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
fn a_new_generation_sends_no_row_of_an_earlier_one() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    // Generation 1: up, a message, its harness dies (`stopped`); then a file of a
    // generation that closed (`closed`).
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.give(vec![prompt(M1, 1, "quick")]);
        r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(5), leader_gone: true });
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Stopped { .. })));
    }
    {
        let mut r = Rig::on(&path, 2);
        r.step(Input::Connected);
        r.give(vec![close(2)]);
        ended_with(&mut r, Duration::from_secs(5));
        r.frame(FromDaemon::Events { after: 0 });
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::Closed { .. })));
    }
    let head = Reader::open(&path).unwrap().head().unwrap();
    let file = Reader::open(&path).unwrap().file().unwrap();
    let mut r = Rig::on(&path, 3);
    r.step(Input::Connected);
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(h)] if h.head == head && h.file == file && !file.is_empty()), "the hello names the file its seqs are of");
    r.give(vec![]);
    // The daemon's position for a new generation is 0 whatever the file holds.
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1"}));
    assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Closed { .. } | ToDaemon::Stopped { .. })), "{:?}", r.sent);
    assert!(r.sent.iter().filter_map(ToDaemon::seq).all(|s| s > head));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::State { .. })));
}

#[test]
fn nothing_but_hello_and_statements_is_sent_before_events_and_the_replay_is_a_suffix() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    let all: Vec<u64> = r.sent.iter().filter_map(ToDaemon::seq).collect();
    r.step(Input::Disconnected);
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.clear();
    r.step(Input::Connected);
    r.give(vec![prompt(M1, 1, "quick")]);
    // Its message ended while the connection was down: stated now, before `events`.
    assert!(matches!(&r.sent[..], [ToDaemon::Hello(_), ToDaemon::Entry(e)] if e.id == M1), "{:?}", r.sent);
    assert_eq!(r.states(M1), vec!["not_done:no_output"]);
    let after = all[0];
    r.frame(FromDaemon::Events { after });
    let replay: Vec<u64> = r.sent.iter().filter_map(ToDaemon::seq).collect();
    assert!(replay.windows(2).all(|w| w[0] < w[1]));
    assert!(replay.iter().all(|s| *s > after));
    assert!(replay.contains(&all[1]));
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::TurnEnded { .. })));
}

#[test]
fn head_is_sent_at_most_once_per_period_after_the_file_grew() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "say", "text": "a"}));
    r.harness(json!({"t": "say", "text": "b"}));
    assert!(r.effects.iter().filter(|e| matches!(e, Effect::SetTimer(Timer::Flush, _))).count() >= 1);
    r.step(Input::Timer(Timer::Flush));
    r.clear();
    r.step(Input::Timer(Timer::Head));
    assert!(matches!(&r.sent[..], [ToDaemon::Head { .. }]));
    r.clear();
    r.step(Input::Timer(Timer::Head));
    assert!(r.sent.is_empty());
}

/// The harness says what runs in the background now; "" is nothing.
fn background(r: &mut Rig, text: &str) -> Vec<Effect> {
    r.harness(json!({"t": "background", "text": text}))
}

/// Each `head` sent, and the text of what it says runs in the background.
fn heads(frames: &[ToDaemon]) -> Vec<(u64, Option<&str>)> {
    frames.iter().filter_map(|f| match f { ToDaemon::Head { head, background } => Some((*head, background.as_ref().map(|b| b.text()))), _ => None }).collect()
}

fn hellos(r: &Rig) -> Vec<Option<&str>> {
    r.sent.iter().filter_map(|f| match f { ToDaemon::Hello(h) => Some(h.background.as_ref().map(|b| b.text())), _ => None }).collect()
}

/// An agent in turn `h1`, its output said.
fn in_a_turn() -> Rig {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.step(Input::Timer(Timer::Head));
    r.clear();
    r
}

/// 3.3: what runs in the background is said only while the agent is idle, and then just before
/// the `idle` row, in the same step: no reader sees "idle" without it, and none sees a
/// turn's own command as one in the background.
#[test]
fn what_runs_in_the_background_goes_just_before_idle_and_not_in_a_turn() {
    let mut r = in_a_turn();
    background(&mut r, "sleep 5");
    r.step(Input::Timer(Timer::Flush));
    r.step(Input::Timer(Timer::Head));
    assert!(matches!(heads(&r.sent)[..], [(_, None)]), "in a turn: {:?}", r.sent);
    r.clear();
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    let head = r.sent.iter().position(|f| matches!(f, ToDaemon::Head { background: Some(b), .. } if b.text() == "sleep 5")).unwrap_or_else(|| panic!("not said: {:?}", r.sent));
    let idle = r.sent.iter().position(|f| matches!(f, ToDaemon::State { state: Live::Idle, .. })).unwrap();
    assert!(head < idle, "{:?}", r.sent);
    assert_eq!(heads(&r.sent).len(), 1);
    // The next turn: the next `head` takes it back, and its end brings it again.
    r.clear();
    r.harness(json!({"t": "started", "turn": "h2"}));
    assert!(heads(&r.sent).is_empty(), "the `working` row is enough: {:?}", r.sent);
    r.step(Input::Timer(Timer::Head));
    assert!(matches!(heads(&r.sent)[..], [(_, None)]), "{:?}", r.sent);
}

/// A turn so short that no `head` came in it: what ended in it is taken back before its `idle`.
#[test]
fn an_idle_row_never_stands_beside_an_old_background() {
    let mut r = in_a_turn();
    background(&mut r, "sleep 5");
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.clear();
    r.harness(json!({"t": "started", "turn": "h2"}));
    background(&mut r, "");
    r.harness(json!({"t": "ended", "turn": "h2", "how": "completed"}));
    assert!(matches!(heads(&r.sent)[..], [(_, None)]), "{:?}", r.sent);
    let at = |f: fn(&ToDaemon) -> bool| r.sent.iter().position(f).unwrap();
    assert!(at(|f| matches!(f, ToDaemon::Head { .. })) < at(|f| matches!(f, ToDaemon::State { state: Live::Idle, .. })), "{:?}", r.sent);
}

/// A turn that leaves what was said as it was sends no `head` of its own: the output's comes at
/// its time, as ever.
#[test]
fn an_idle_row_with_nothing_new_to_say_brings_no_head() {
    let mut r = in_a_turn();
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(heads(&r.sent).is_empty(), "{:?}", r.sent);
}

/// While the agent is idle a change goes with the output's next `head`, and that may be before
/// its own row is committed: the number stays the last committed one, and moves with the row.
#[test]
fn a_change_while_idle_goes_with_the_next_head_at_the_committed_number() {
    let mut r = in_a_turn();
    background(&mut r, "sleep 5");
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    let said = heads(&r.sent)[0].0;
    r.clear();
    background(&mut r, "");
    assert!(r.sent.is_empty(), "{:?}", r.sent);
    r.step(Input::Timer(Timer::Head));
    assert_eq!(heads(&r.sent), [(said, None)], "before its row is committed");
    r.clear();
    r.step(Input::Timer(Timer::Flush));
    r.step(Input::Timer(Timer::Head));
    assert!(matches!(heads(&r.sent)[..], [(n, None)] if n > said), "{:?}", r.sent);
    r.clear();
    r.step(Input::Timer(Timer::Head));
    assert!(r.sent.is_empty(), "said once: {:?}", r.sent);
}

/// The display adds no row: what the harness said is the one row it always was (4.1).
#[test]
fn what_runs_in_the_background_writes_no_row_of_its_own() {
    let mut r = in_a_turn();
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    r.step(Input::Timer(Timer::Flush));
    let before = rows_of(&r, false).len();
    background(&mut r, "sleep 5");
    r.step(Input::Timer(Timer::Flush));
    r.step(Input::Timer(Timer::Head));
    let rows = rows_of(&r, false);
    assert_eq!(rows[before..].iter().map(|x| x.kind.as_str()).collect::<Vec<_>>(), ["other"]);
}

/// A `hello` says what holds as it is made; a change that comes before `events`, when nothing
/// can be sent, is said at `events` (3.5), with what the first `give` began.
#[test]
fn hello_says_what_runs_in_the_background_and_events_what_changed_since() {
    let idle = |text: &str| {
        let mut r = in_a_turn();
        background(&mut r, text);
        r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
        r.step(Input::Timer(Timer::Head));
        r.step(Input::Disconnected);
        r.clear();
        r.step(Input::Connected);
        r
    };
    let mut r = idle("sleep 5");
    assert_eq!(hellos(&r), [Some("sleep 5")]);
    background(&mut r, "");
    r.step(Input::Timer(Timer::Flush));
    r.step(Input::Timer(Timer::Head));
    r.give(vec![]);
    assert!(heads(&r.sent).is_empty(), "before `events`: {:?}", r.sent);
    r.frame(FromDaemon::Events { after: 0 });
    assert!(matches!(heads(&r.sent)[..], [(_, None)]), "{:?}", r.sent);

    // The first `give` begins a turn: no longer idle at `events`.
    let mut r = idle("sleep 5");
    r.give(vec![prompt(M1, 1, "go")]);
    r.frame(FromDaemon::Events { after: 0 });
    assert!(matches!(heads(&r.sent)[..], [(_, None)]), "{:?}", r.sent);

    // Nothing changed: `events` brings no `head`.
    let mut r = idle("sleep 5");
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    assert!(heads(&r.sent).is_empty(), "{:?}", r.sent);

    // In a turn, `hello` says none.
    let mut r = in_a_turn();
    background(&mut r, "sleep 5");
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    assert_eq!(hellos(&r), [None]);
}

/// A change that finds the window full stays owed until it is handed over, as it is then, and
/// goes before the rows that waited.
#[test]
fn a_change_that_finds_the_window_full_is_said_when_there_is_room() {
    let mut r = replay_of(300);
    background(&mut r, "sleep 5");
    r.step(Input::Timer(Timer::Flush));
    r.step(Input::Timer(Timer::Head));
    background(&mut r, "make all");
    assert!(heads(&r.sent).is_empty(), "{:?}", r.sent.len());
    let before = r.sent.len();
    r.step(Input::Drained { taken: 1 });
    assert!(matches!(heads(&r.sent[before..])[..], [(_, Some("make all"))]), "{:?}", &r.sent[before..]);
}

/// The note "cannot be used now" holds nothing back (4.5): what runs in the background is said
/// with the `idle` of the turn that failed, and not again with the one at the note's end.
#[test]
fn what_runs_in_the_background_is_said_while_the_note_stands() {
    let mut r = in_a_turn();
    background(&mut r, "sleep 5");
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "failed"}));
    assert!(matches!(heads(&r.sent)[..], [(_, Some("sleep 5"))]), "{:?}", r.sent);
    r.step(Input::Timer(Timer::Head));
    r.clear();
    r.harness(json!({"t": "usable"}));
    assert_eq!(last_state(&r), Some(Live::Idle));
    assert!(heads(&r.sent).is_empty(), "{:?}", r.sent);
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
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r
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
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    let first = r.sent.iter().filter(|f| f.seq().is_some()).count();
    assert!(first < WINDOW && first > 0, "{first}");
    // A close is still read at once, behind no replay.
    r.give(vec![close(1)]);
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
fn statements_count_toward_the_window_and_one_waiting_gives_way_to_the_next_of_its_id() {
    let mut r = replay_of(300);
    assert_eq!(r.handed, WINDOW as u64);
    // The window is full: a `give` of the same message, again and again, hands nothing.
    r.harness(json!({"t": "started", "turn": "h1"}));
    for _ in 0..300 {
        r.give(vec![prompt(M1, 1, "quick")]);
    }
    assert_eq!(r.handed, WINDOW as u64, "a statement handed past the window");
    assert!(r.stated(M1).is_empty());
    // Room: the statement first, once, as the entry is now.
    r.step(Input::Drained { taken: 1 });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Entry(e)) if e.id == M1));
    for _ in 0..5 {
        r.drain();
    }
    assert_eq!(r.states(M1), vec!["todo"]);
}

/// The statements that wait go in the order their latest was made: one that gives way to
/// the next of its id goes where that one was made, after the others (3.3).
#[test]
fn waiting_statements_go_in_the_order_their_latest_was_made() {
    let mut r = replay_of(300);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.give(vec![prompt(M1, 1, "one")]);
    r.give(vec![prompt(M2, 2, "two")]);
    r.give(vec![prompt(M1, 1, "one")]);
    let before = r.sent.len();
    r.step(Input::Drained { taken: 2 });
    let ids: Vec<&str> = r.sent[before..].iter().filter_map(|f| match f { ToDaemon::Entry(e) => Some(e.id.as_str()), _ => None }).collect();
    assert_eq!(ids, [M2, M1]);
}

#[test]
fn an_exit_waits_until_the_connection_took_every_notice_up_to_closed() {
    let mut r = replay_of(300);
    r.give(vec![close(1)]);
    ended_with(&mut r, Duration::from_secs(4));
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
    // Its `begun`, not yet handed when it ended, gave way to its end.
    assert_eq!(r.states("close:c1"), vec!["effect"]);
    let exit = r.effects.iter().position(|e| matches!(e, Effect::Exit(_))).unwrap();
    let last_send = r.effects.iter().rposition(|e| matches!(e, Effect::Send(_))).unwrap();
    assert!(last_send < exit);

    // With nothing left of the forced end's time it exits at once; the daemon reads the file.
    let mut r = replay_of(300);
    r.give(vec![close(1)]);
    ended(&mut r);
    assert_eq!(r.exited, Some(0));
}

/// 6.1.1: an end whose harness is not known gone (the forced end ran out with it there, a
/// failed wait, a failed start whose harness was not seen to exit) is final for its start.
/// The warning is written and the sidecar exits at once, whatever the connection has taken
/// (the daemon reads the file): no input after it is taken, so no close that comes then
/// begins a second end, which, with no harness left to hold, would say `closed`.
#[test]
fn an_end_not_known_gone_is_final_for_its_start() {
    let not_gone = [
        Input::Ended { reason: Some("its exit cannot be read".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(4), leader_gone: false },
        Input::SpawnFailed { reason: "the start failed".into(), group: CloseOutcome::default(), leader_gone: false },
    ];
    for end in not_gone {
        let mut r = replay_of(300);
        r.step(end.clone());
        assert_eq!(r.exited, Some(0), "{end:?}: the sidecar waits for the connection, a close can still come");
        let before = r.effects.len();
        r.give(vec![close(1)]);
        assert!(r.effects[before..].is_empty(), "{end:?}: an input after the warning was taken: {:?}", &r.effects[before..]);
        let kinds: Vec<String> = rows_of(&r, false).into_iter().map(|x| x.kind).collect();
        assert!(!kinds.iter().any(|k| k == "closed" || k == "stopped"), "{end:?}: {kinds:?}");
        assert!(rows_of(&r, false).iter().any(|x| x.kind == "notice" && x.body["level"] == "warning"), "{end:?}: no warning");
    }
}

#[test]
fn a_delivery_read_while_the_exit_waits_for_the_connection_is_carried_out() {
    let mut r = replay_of(300);
    // The harness dies; `stopped` is written and the exit waits for the connection.
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(4), leader_gone: true });
    assert_eq!(r.exited, None);
    r.give(vec![prompt(M1, 1, "late"), stop("order:s1", 1, 1), close(1)]);
    // The harness is reaped: the close's end looks for its markers only, and ends.
    ended_with(&mut r, Duration::from_secs(4));
    assert_eq!(kept(&r, M1), "todo");
    assert_eq!(kept(&r, "order:s1"), "not_done:turn_ended");
    assert_eq!(kept(&r, "close:c1"), "effect");
}

#[test]
fn a_late_acknowledgment_releases_only_the_frames_it_names() {
    let mut r = replay_of(600);
    assert_eq!(r.handed, WINDOW as u64);
    // A word for the first 100 frames only: 100 more are handed, the window never exceeded.
    r.step(Input::Drained { taken: 100 });
    assert_eq!(r.handed, 100 + WINDOW as u64);
    r.give(vec![close(1)]);
    ended_with(&mut r, Duration::from_secs(4));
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

// ---- the harness and its output ---------------------------------------------------------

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
fn when_the_harness_dies_everything_begun_is_settled_then_stopped() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "silent")]);
    r.harness(json!({"t": "request", "req": 1, "kind": "command", "options": ["accept"]}));
    let seq = opened(&r);
    r.give(vec![answer("order:a1", 1, seq, "accept"), prompt(M2, 2, "quick")]);
    r.step(Input::Ended { reason: Some("the harness exited with status 1".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(5), leader_gone: true });
    assert_eq!(r.states(M1), vec!["begun", "unknown"]);
    assert_eq!(r.states("order:a1"), vec!["begun", "unknown"]);
    assert_eq!(r.states(M2), vec!["todo"]);
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { how: Settled::Gone, .. })));
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(_), .. })));
    assert_eq!(r.exited, Some(0));
}

#[test]
fn a_harness_that_fails_before_up_is_ended_and_stopped() {
    let mut r = Rig::new(1);
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "fail", "reason": "no thread"}));
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(5), leader_gone: true });
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(s), .. }) if s == "no thread"));
}

#[test]
fn a_broken_input_ends_the_harness_and_settles_what_was_begun() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "silent")]);
    r.step(Input::InputBroken { reason: "EPIPE".into() });
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(5), leader_gone: true });
    assert_eq!(r.states(M1), vec!["begun", "unknown"]);
    assert!(matches!(r.sent.last(), Some(ToDaemon::Stopped { reason: Some(s), .. }) if s.contains("input")));
}

#[test]
fn a_harness_that_dies_mid_turn_ends_the_span_unknown() {
    let mut r = Rig::new(1);
    r.up();
    r.give(vec![prompt(M1, 1, "quick")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    ended(&mut r);
    assert!(matches!(&r.turn_ends()[..], [ToDaemon::TurnEnded { turn: 1, how: TurnHow::Unknown, .. }]), "{:?}", r.turn_ends());
    let end = r.sent.iter().position(|f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    let stopped = r.sent.iter().position(|f| matches!(f, ToDaemon::Stopped { .. })).unwrap();
    assert!(end < stopped);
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
    r.step(Input::Timer(Timer::Flush));
    assert_eq!(r.effects.iter().filter(|e| matches!(e, Effect::Commit(_))).count(), 1);
    // A row that has a notice is committed at once, with the output before it.
    r.harness(json!({"t": "say", "text": "z"}));
    r.give(vec![prompt(M1, 1, "quick")]);
    let last = r.effects.iter().rev().find_map(|e| match e { Effect::Commit(tx) => Some(tx.clone()), _ => None }).unwrap();
    assert!(last.rows.windows(2).all(|p| p[0].seq < p[1].seq));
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
    r.step(Input::Timer(Timer::Flush));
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
    assert!(all.iter().any(|x| x.kind == "turn" && x.raw.is_some()));
    assert!(all.iter().filter(|x| x.kind == "state").skip(1).all(|x| x.raw.is_none()));
    let plain = rows_of(&r, false);
    assert!(plain.iter().all(|x| x.kind != "frame" && x.raw.is_none()));
    // A line that produced only a frame is in a `frame` row: a `resolved` that names no
    // request gives the core no fact.
    r.harness(json!({"t": "resolved", "req": 99}));
    r.step(Input::Timer(Timer::Flush));
    let last = rows_of(&r, true).into_iter().last().unwrap();
    assert_eq!((last.kind.as_str(), &last.body), ("frame", &json!({})));
}

#[test]
fn a_tool_row_keeps_fields_it_does_not_read() {
    let mut r = Rig::new(1);
    r.up();
    r.harness(json!({"t": "tool", "item": "c1", "phase": "started", "title": "ls", "pid": 4242}));
    r.step(Input::Timer(Timer::Flush));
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
    r.step(Input::Timer(Timer::Flush));
    let all = rows_of(&r, true);
    let d = all.iter().find(|x| x.kind == "delta").unwrap();
    assert_eq!((d.body["text"].as_str(), &d.raw), (Some("piece"), &None));
    assert!(!all.iter().any(|x| x.raw.as_deref() == Some(delta.to_string().as_bytes())), "a delta's line is in a raw");
    assert_eq!(all.iter().filter(|x| x.raw.as_deref() == Some(&odd[..])).count(), 1, "the odd line, byte for byte");
    assert!(workriver_sidecar::core::keeps_raw("message") && !workriver_sidecar::core::keeps_raw("delta"));
}

#[test]
fn joined_delta_pieces_keep_no_frame_and_the_line_that_gives_them_out_keeps_its_own() {
    let mut r = Rig::of(1, fake::Fake::joining());
    r.up();
    let say = json!({"t": "say", "text": "done"});
    for piece in ["a", "b", "c"] {
        r.harness(json!({"t": "delta", "text": piece}));
    }
    r.harness(say.clone());
    r.step(Input::Timer(Timer::Flush));
    let rows = rows_of(&r, true);
    let raws: Vec<Vec<u8>> = rows.iter().filter_map(|x| x.raw.clone()).collect();
    let up = json!({"t": "up", "session": "s1", "model": "m", "version": "v"});
    assert_eq!(raws, vec![up.to_string().into_bytes(), say.to_string().into_bytes()]);
    let deltas: Vec<&str> = rows.iter().filter(|x| x.kind == "delta").map(|x| x.body["text"].as_str().unwrap()).collect();
    assert_eq!(deltas, vec!["abc"]);
}

#[test]
fn a_piece_the_adapter_holds_is_given_out_at_the_flush_and_at_the_end() {
    for end in ["flush", "end"] {
        let mut r = Rig::of(1, fake::Fake::joining());
        r.up();
        // One piece, which a joining adapter holds for the next.
        r.harness(json!({"t": "delta", "text": "last piece"}));
        if end == "flush" {
            r.step(Input::Timer(Timer::Flush));
        } else {
            r.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::from_secs(4), leader_gone: true });
        }
        let text: String = rows_of(&r, true).iter().filter(|x| x.kind == "delta").map(|x| x.body["text"].as_str().unwrap().to_owned()).collect();
        assert_eq!(text, "last piece", "{end}");
        assert!(rows_of(&r, true).iter().all(|x| x.kind != "delta" || x.raw.is_none()));
    }
}

// ---- pieces joined in one row (sidecar.md 4.1) --------------------------------------------

/// A streamed piece as an adapter gives one, of any item and `of`.
fn piece(item: Value, of: &str, text: &str) -> Value {
    json!({"t": "delta", "item": item, "of": of, "text": text})
}

/// The `delta` rows committed: each its `seq`, turn, item, `of` and text.
fn pieces(r: &Rig) -> Vec<(u64, u32, Value, String, String)> {
    let s = |v: &Value| v.as_str().unwrap().to_owned();
    r.rows().into_iter().filter(|x| x.kind == "delta").map(|x| (x.seq, x.turn, x.body["item"].clone(), s(&x.body["of"]), s(&x.body["text"]))).collect()
}

/// The texts alone.
fn texts(r: &Rig) -> Vec<String> {
    pieces(r).into_iter().map(|p| p.4).collect()
}

/// The pieces of one item within one batch are one row, which has the `seq` and the time of the
/// first; no `seq` is left out, and the batch is committed when it was before: 100 ms after its
/// first row. A piece after the flush begins a new row. Red: a row for each piece; a `seq` taken
/// for a piece that was joined; a timer set again by each piece.
#[test]
fn the_pieces_of_one_item_in_a_batch_are_one_row() {
    let mut r = Rig::new(1);
    r.up();
    let head = r.rows().last().unwrap().seq;
    r.clear();
    for text in ["one ", "", "\"two\"\n", "三"] {
        r.harness(piece(json!("a"), "message", text));
    }
    let timers = |r: &Rig| r.effects.iter().filter(|e| matches!(e, Effect::SetTimer(Timer::Flush, d) if *d == Duration::from_millis(100))).count();
    assert_eq!((timers(&r), r.rows().len()), (1, 0));
    r.harness(json!({"t": "say", "item": "a", "text": "whole"}));
    r.step(Input::Timer(Timer::Flush));
    r.harness(piece(json!("a"), "message", "late"));
    assert_eq!(timers(&r), 2);
    r.step(Input::Timer(Timer::Flush));
    assert_eq!(texts(&r), ["one \"two\"\n三", "late"]);
    assert_eq!(r.rows().iter().map(|x| x.seq).collect::<Vec<_>>(), [head + 1, head + 2, head + 3]);
    // The time of its first piece, as where that came alone.
    let mut alone = Rig::new(1);
    alone.up();
    alone.clear();
    alone.harness(piece(json!("a"), "message", "one "));
    alone.step(Input::Timer(Timer::Flush));
    assert_eq!(r.rows()[0].at, alone.rows()[0].at);
}

/// A piece that comes after its item's whole, in the same batch, is a row after it. Red: the piece
/// in the row before the whole, which then holds text the whole was given without.
#[test]
fn a_piece_after_the_whole_of_its_item_stands_after_it() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    r.harness(piece(json!("a"), "message", "1"));
    r.harness(json!({"t": "say", "item": "a", "text": "1"}));
    r.harness(piece(json!("a"), "message", "2"));
    assert_eq!(r.rows().len(), 0, "one batch");
    r.step(Input::Timer(Timer::Flush));
    let rows: Vec<(String, Value, Value)> = r.rows().into_iter().map(|x| (x.kind, x.body["item"].clone(), x.body["text"].clone())).collect();
    assert_eq!(rows, [("delta", "1"), ("message", "1"), ("delta", "2")].map(|(kind, text)| (kind.to_owned(), json!("a"), json!(text))));
}

/// A piece joins the newest row alone, `frame` rows passed over, and only one of its own item,
/// `of` and turn: none moves before a row it followed. Red: a piece joined with an older row of
/// its item; two parts of one item, two turns or two items with no name in one row; a `frame`
/// row that parts two pieces.
#[test]
fn a_piece_joins_only_the_newest_row_and_only_its_own() {
    let frame = json!({"t": "resolved", "req": 99});
    let a = |text: &str| piece(json!("a"), "message", text);
    for (name, lines, want) in [
        ("two items at once", vec![a("1"), piece(json!("b"), "message", "x"), a("2"), a("3")], vec!["1", "x", "23"]),
        ("two parts of one item", vec![a("1"), piece(json!("a"), "reasoning", "x"), a("2")], vec!["1", "x", "2"]),
        ("a frame row between", vec![a("1"), frame.clone(), frame, a("2")], vec!["12"]),
        ("another row between", vec![a("1"), json!({"t": "unheard-of"}), a("2")], vec!["1", "2"]),
        ("a row with a notice between, of one line", vec![a("1"), json!({"t": "mixed", "item": "a"})], vec!["1", "x"]),
        ("no item", vec![piece(Value::Null, "message", "1"), piece(Value::Null, "message", "2"), piece(json!(""), "message", "3"), piece(json!(""), "message", "4")], vec!["1", "2", "3", "4"]),
    ] {
        let mut r = Rig::new(1);
        r.up();
        r.clear();
        let odd = lines.iter().filter(|l| l["t"] == "resolved").count();
        for l in lines {
            r.harness(l);
        }
        r.step(Input::Timer(Timer::Flush));
        assert_eq!(texts(&r), want, "{name}");
        let seqs: Vec<u64> = r.rows().iter().map(|x| x.seq).collect();
        assert!(seqs.windows(2).all(|p| p[0] + 1 == p[1]), "{name}: {seqs:?}");
        assert_eq!(r.rows().iter().filter(|x| x.kind == "frame").count(), odd, "{name}");
    }
}

/// A turn's start and end are rows of their own, so the pieces of two turns are never one row,
/// though an item's name can come again. Red: a piece of turn 2 in a row of turn 1.
#[test]
fn a_piece_of_another_turn_begins_a_row() {
    let mut r = Rig::new(1);
    r.up();
    for h in ["h1", "h2"] {
        r.harness(json!({"t": "started", "turn": h}));
        r.harness(piece(json!("a"), "message", h));
        r.harness(json!({"t": "ended", "turn": h, "how": "completed"}));
    }
    r.step(Input::Timer(Timer::Flush));
    assert_eq!(pieces(&r).into_iter().map(|p| (p.1, p.4)).collect::<Vec<_>>(), [(1, "h1".into()), (2, "h2".into())]);
}

/// A joined row's body stays below 64 KiB as it is stored, with JSON's escapes, whatever the
/// pieces are; the text is whole across the rows. One piece alone is never cut. Red: the bound
/// counted on the text, which the escapes of a control character make six times as long.
#[test]
fn a_joined_body_stays_below_its_bound_as_it_is_stored() {
    const BOUND: usize = 64 * 1024;
    for text in ["plain text ", "\u{1}\u{2}", "\"\\\n", "字🙂"] {
        let mut r = Rig::new(1);
        r.up();
        r.clear();
        let n = 3 * BOUND / text.len();
        for _ in 0..n {
            r.harness(piece(json!("a"), "message", text));
        }
        r.step(Input::Timer(Timer::Flush));
        let sizes: Vec<usize> = r.rows().iter().map(|x| x.body.to_string().len()).collect();
        let one = serde_json::to_string(text).unwrap().len() - 2;
        let (last, full) = sizes.split_last().unwrap();
        assert!(full.len() > 1 && full.iter().all(|s| *s < BOUND && *s + one >= BOUND), "{text:?}: {sizes:?}");
        assert!(*last < BOUND);
        assert!(texts(&r).concat() == text.repeat(n), "{text:?}");
    }
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    let big = "x".repeat(BOUND);
    for text in ["a", &big, "b"] {
        r.harness(piece(json!("a"), "message", text));
    }
    r.step(Input::Timer(Timer::Flush));
    assert!(texts(&r) == ["a", &big, "b"]);
}

// ---- a request that holds nothing, and its limit (sidecar.md 4.5, 14.1.3 commit 2) ------

/// A request of harness id `req` that holds nothing, with a limit of `ms` if given.
fn offers(r: &mut Rig, req: u64, h: Option<&str>, ms: Option<u64>) -> u64 {
    r.harness(json!({"t": "request", "req": req, "turn": h, "kind": "denied", "options": ["approve_retry"], "holds": false, "expires_ms": ms}));
    opened(r)
}

fn request_timers(r: &Rig) -> Vec<(u64, Duration)> {
    r.effects.iter().filter_map(|e| match e { Effect::SetTimer(Timer::Request(s), d) => Some((*s, *d)), _ => None }).collect()
}

fn row_of(r: &Rig, seq: u64) -> workriver_sidecar::file::Row {
    rows_of(r, false).into_iter().find(|x| x.seq == seq).unwrap()
}

#[test]
fn h1_a_request_that_holds_nothing_changes_nothing_under_way() {
    // Idle: the state, the span and its count are what they were; then a message is begun.
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    let seq = offers(&mut r, 5, None, None);
    assert!(r.sent.iter().all(|f| !matches!(f, ToDaemon::State { .. } | ToDaemon::TurnEnded { .. })), "{:?}", r.sent);
    assert!(rows_of(&r, false).iter().all(|x| x.kind != "turn"), "no span begun");
    assert_eq!(row_of(&r, seq).turn, 0, "the last span, none yet");
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 1);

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
    // The first word outside a span: no span begins; the agent stays free.
    r.clear();
    offers(&mut r, 6, Some("h9"), None);
    assert!(rows_of(&r, false).iter().filter(|x| x.kind == "turn" && x.body["phase"] == "started").count() == 1);
    r.give(vec![prompt(M1, 1, "quick")]);
    assert_eq!(r.prompt_writes(M1), 1);
}

#[test]
fn h2_a_limit_settles_an_unanswered_request_and_writes_nothing() {
    let mut r = Rig::new(1);
    r.up();
    r.clear();
    let seq = offers(&mut r, 5, None, Some(60_000));
    let row = row_of(&r, seq);
    let at = humantime::parse_rfc3339(&row.at).unwrap();
    assert_eq!(row.body["expires"], json!(humantime::format_rfc3339_millis(at + Duration::from_secs(60)).to_string()));
    assert_eq!(request_timers(&r), vec![(seq, Duration::from_secs(60))]);
    r.clear();
    r.later(Duration::from_secs(60));
    r.step(Input::Timer(Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { request, how: Settled::Withdrawn, .. } if *request == seq)));
    assert!(r.written.is_empty());
}

#[test]
fn h3_a_limit_leaves_a_begun_answer_to_its_word() {
    for word in ["resolved", "answer_refused"] {
        let mut r = Rig::of(1, with(|a| a.replies = true));
        r.up();
        let seq = offers(&mut r, 5, None, Some(60_000));
        r.give(vec![answer("order:a1", 1, seq, "approve_retry")]);
        r.wrote("order:a1");
        r.later(Duration::from_secs(60));
        r.step(Input::Timer(Timer::Request(seq)));
        assert!(settled_of(&r, seq).is_empty(), "{word}");
        assert_eq!(r.states("order:a1"), vec!["begun"], "{word}");
        r.harness(json!({"t": word, "req": 5, "instance": 1}));
        if word == "resolved" {
            assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
            assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
        } else {
            assert_eq!(r.states("order:a1"), vec!["begun", "not_done:refused"]);
            assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
        }
    }
}

#[test]
fn h4_an_answer_after_the_limit_finds_the_request_ended() {
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(Duration::from_secs(60));
    r.step(Input::Timer(Timer::Request(seq)));
    r.give(vec![answer("order:a1", 1, seq, "approve_retry")]);
    assert_eq!(r.states("order:a1"), vec!["not_done:request_ended"]);
}

/// The limit is the instant the `request` row records (4.5); the timer only wakes the core.
/// Every input compares its time with that instant: past it, an answer and the timer that
/// are ready together find the request settled in either order, and `hello` does not list
/// it; before it, the timer settles nothing and asks again for what is left.
#[test]
fn h4_the_limit_is_the_instant_the_row_records() {
    for order in ["answer first", "timer first"] {
        let mut r = Rig::new(1);
        r.up();
        let seq = offers(&mut r, 5, None, Some(60_000));
        r.later(Duration::from_secs(60));
        if order == "answer first" {
            r.give(vec![answer("order:a1", 1, seq, "approve_retry")]);
            r.step(Input::Timer(Timer::Request(seq)));
        } else {
            r.step(Input::Timer(Timer::Request(seq)));
            r.give(vec![answer("order:a1", 1, seq, "approve_retry")]);
        }
        assert_eq!(r.states("order:a1"), vec!["not_done:request_ended"], "{order}");
        assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn], "{order}");
        assert!(answer_line(&r, "order:a1").is_none(), "{order}: an answer written after the limit");
    }
    // `hello` after the instant, the timer not yet given: the request is settled first.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.step(Input::Disconnected);
    r.later(Duration::from_secs(60));
    r.clear();
    r.step(Input::Connected);
    assert!(matches!(r.sent.first(), Some(ToDaemon::Hello(_))), "{:?}", r.sent.first());
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
    // The timer before the instant (a clock that runs another way than the loop's): nothing
    // settles, and one timer is asked for what is left.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(Duration::from_secs(20));
    r.clear();
    r.step(Input::Timer(Timer::Request(seq)));
    assert!(settled_of(&r, seq).is_empty());
    let left = request_timers(&r);
    assert!(matches!(&left[..], [(s, d)] if *s == seq && *d < Duration::from_secs(40) && *d > Duration::from_secs(39)), "{left:?}");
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
    r.later(Duration::from_secs(60));
    r.clear();
    let effects = r.step(Input::Connected);
    let settled = rows_of(&r, false).into_iter().find(|x| x.kind == "settled" && x.body["request"] == seq).expect("settled at the limit").seq;
    let commit = effects.iter().position(|e| matches!(e, Effect::Commit(tx) if tx.rows.iter().any(|x| x.seq == settled))).expect("the settled row's commit");
    let hello = effects.iter().position(|e| matches!(e, Effect::Send(ToDaemon::Hello(_)))).expect("hello");
    assert!(commit < hello, "hello at effect {hello}, the settled row's commit at effect {commit}");
    let Effect::Send(ToDaemon::Hello(h)) = &effects[hello] else { unreachable!() };
    assert!(h.head >= settled, "{h:?}");
}

#[test]
fn head_timer_after_a_limit_reports_the_settlement() {
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.later(Duration::from_secs(60));
    let effects = r.step(Input::Timer(Timer::Head));
    let settled = rows_of(&r, false).into_iter().find(|x| x.kind == "settled" && x.body["request"] == seq).expect("settled at the limit").seq;
    assert!(effects.iter().any(|e| matches!(e, Effect::Send(ToDaemon::Head { head, .. }) if *head == settled)));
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
    r.step(Input::Timer(Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Gone]);
    // The timer after the request settled: nothing.
    let mut r = Rig::new(1);
    r.up();
    let seq = offers(&mut r, 5, None, Some(60_000));
    r.harness(json!({"t": "resolved", "req": 5}));
    r.step(Input::Timer(Timer::Request(seq)));
    assert_eq!(settled_of(&r, seq), vec![Settled::Withdrawn]);
}

/// A request resolved with an answer begun is `answered` at once, and holds nothing more;
/// another that holds keeps the agent blocked and the span open.
#[test]
fn h7_a_resolved_request_with_an_answer_begun_holds_nothing() {
    let mut r = Rig::of(1, with(|a| a.replies = true));
    r.up();
    r.harness(json!({"t": "started", "turn": "h1"}));
    let seq = asks(&mut r, 7, Some("h1"));
    let other = asks(&mut r, 8, Some("h1"));
    assert_eq!(last_state(&r), Some(Live::Blocked));
    r.give(vec![answer("order:a1", 1, seq, "accept")]);
    r.harness(json!({"t": "resolved", "req": 7}));
    assert_eq!(r.states("order:a1"), vec!["begun", "effect"]);
    assert_eq!(settled_of(&r, seq), vec![Settled::Answered]);
    assert_eq!(last_state(&r), Some(Live::Blocked));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.turn_ends().is_empty());
    r.harness(json!({"t": "resolved", "req": 8}));
    assert_eq!(settled_of(&r, other), vec![Settled::Withdrawn]);
    assert_eq!(r.turn_ends().len(), 1);
    assert_eq!(last_state(&r), Some(Live::Idle));
}

// ---- the guide (sidecar.md 5.1, 14.1.3) -------------------------------------------------

/// A rig of `generation` on `path` whose launch has the guide `hash`, and resumes `resume`.
fn guided(path: &std::path::Path, generation: u32, hash: Option<&str>, resume: Option<&str>) -> Rig {
    let mut l = workriver_sidecar::testing::launch(generation, std::path::Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", path.parent().unwrap());
    l.guide = hash.map(|h| workriver_sidecar::launch::Guide { hash: h.into(), text: format!("the guide {h}") });
    l.resume = resume.map(str::to_owned);
    Rig::launched(path, l, fake::Fake::default())
}

/// Connected, the first `give`, `events`, the harness started and up on `session`, with the
/// guide a new session was given, if any.
fn up_on(r: &mut Rig, session: &str, guide: Option<&str>) {
    r.records = true;
    r.step(Input::Connected);
    r.give(vec![]);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": session, "guide": guide}));
}

/// The guide the prompt of entry `id` was written with, and its row's.
fn prompt_guide(r: &Rig, id: &str) -> (Option<String>, Option<String>) {
    let write = r.written.iter().find(|(v, _)| v["t"] == "prompt" && v["id"] == id).map(|(v, _)| v["guide"].as_str().map(str::to_owned)).expect("the prompt was written");
    let row = rows_of(r, false).into_iter().find(|x| x.kind == "prompt" && x.body["id"] == id).map(|x| x.body["guide"].as_str().map(str::to_owned)).expect("its row");
    (write, row)
}

/// A message to the harness that takes effect in its own harness turn, which then ends.
fn prompted(r: &mut Rig, id: &str, h: &str) {
    r.give(vec![prompt(id, 1, "do")]);
    runs(r, h, id);
}

#[test]
fn g1_a_session_is_given_the_guide_it_does_not_hold_until_a_message_with_it_takes_effect() {
    let text = |h: &str| format!("the guide {h}");
    // A new session: the harness was given it at its start.
    let dir = output_dir();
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
    prompted(&mut r, "prompt:m2/human", "h2");
    assert_eq!(prompt_guide(&r, "prompt:m2/human"), (None, None));
    drop(r);
    // One whose file has another: the next message carries it, until one carrying it takes
    // effect; one refused, or with no output, leaves it to the next.
    let mut r = guided(&path, 3, Some("g2"), Some("s1"));
    up_on(&mut r, "s1", None);
    r.give(vec![prompt("prompt:m3/human", 1, "do")]);
    assert_eq!(prompt_guide(&r, "prompt:m3/human"), (Some(text("g2")), Some("g2".into())));
    r.harness(json!({"t": "refused", "id": "prompt:m3/human", "error": "no"}));
    r.give(vec![prompt("prompt:m4/human", 1, "do")]);
    r.harness(json!({"t": "started", "turn": "h4"}));
    r.harness(json!({"t": "echo", "id": "prompt:m4/human", "turn": "h4"}));
    r.harness(json!({"t": "ended", "turn": "h4", "how": "completed"}));
    assert_eq!(kept(&r, "prompt:m4/human"), "not_done:no_output");
    assert_eq!(prompt_guide(&r, "prompt:m4/human"), (Some(text("g2")), Some("g2".into())), "with no effect the next message carries it again");
    prompted(&mut r, "prompt:m5/human", "h5");
    assert_eq!(prompt_guide(&r, "prompt:m5/human"), (Some(text("g2")), Some("g2".into())));
    prompted(&mut r, "prompt:m6/human", "h6");
    assert_eq!(prompt_guide(&r, "prompt:m6/human"), (None, None), "after its effect none");
    drop(r);
    // The file's last guided message that took effect is what the session holds.
    let mut r = guided(&path, 4, Some("g2"), Some("s1"));
    up_on(&mut r, "s1", None);
    prompted(&mut r, "prompt:m7/human", "h7");
    assert_eq!(prompt_guide(&r, "prompt:m7/human"), (None, None));
    drop(r);
    // Another session of the same file holds nothing of it.
    let mut r = guided(&path, 5, Some("g2"), Some("s9"));
    up_on(&mut r, "s9", None);
    prompted(&mut r, "prompt:m8/human", "h8");
    assert_eq!(prompt_guide(&r, "prompt:m8/human"), (Some(text("g2")), Some("g2".into())));
    drop(r);
    // A resume that came up on another session than the one asked: a new session, which
    // holds nothing of what the file recorded of the one asked.
    let mut r = guided(&path, 6, Some("g2"), Some("s1"));
    up_on(&mut r, "s8", None);
    prompted(&mut r, "prompt:m9/human", "h9");
    assert_eq!(prompt_guide(&r, "prompt:m9/human"), (Some(text("g2")), Some("g2".into())));
    // One with no file.
    let dir = output_dir();
    let mut r = guided(&dir.path().join("output.sqlite"), 1, Some("g1"), Some("s1"));
    up_on(&mut r, "s1", None);
    prompted(&mut r, "prompt:m1/human", "h1");
    assert_eq!(prompt_guide(&r, "prompt:m1/human"), (Some(text("g1")), Some("g1".into())));
}

#[test]
fn g2_no_guide_is_given_and_no_row_has_one() {
    let dir = output_dir();
    let mut r = guided(&dir.path().join("output.sqlite"), 1, None, None);
    up_on(&mut r, "s1", None);
    prompted(&mut r, M1, "h1");
    prompted(&mut r, M2, "h2");
    assert!(r.written.iter().all(|(v, _)| v.get("guide").is_none()));
    assert!(rows_of(&r, true).iter().all(|x| x.body.get("guide").is_none()));
}

/// A span of two harness turns: a message's turn, a request of it that holds the span open
/// after it ends, then a turn the harness starts itself.
fn two_turns(r: &mut Rig) {
    r.give(vec![prompt(M1, 1, "one")]);
    r.harness(json!({"t": "started", "turn": "h1"}));
    r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    asks(r, 7, Some("h1"));
    r.harness(json!({"t": "ended", "turn": "h1", "how": "completed", "usage": {"n": 1}, "diff": "d1"}));
    assert!(!rows_of(r, false).iter().any(|x| x.kind == "turn" && x.body["phase"] == "ended"), "the span goes on");
    r.harness(json!({"t": "started", "turn": "h2"}));
}

#[test]
fn g3_the_turn_row_has_the_last_harness_turns_usage_and_diff() {
    let mut r = Rig::new(1);
    r.up();
    two_turns(&mut r);
    r.harness(json!({"t": "ended", "turn": "h2", "how": "completed", "usage": {"n": 2}, "diff": "d2"}));
    r.harness(json!({"t": "resolved", "req": 7}));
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
        two_turns(&mut r);
        if by == "close" {
            r.give(vec![close(1)]);
        }
        ended(&mut r);
        let end = rows_of(&r, false).into_iter().find(|x| x.kind == "turn" && x.body["phase"] == "ended").expect("the span's end");
        assert_eq!(end.body["how"], "unknown", "{by}");
        assert!(end.body["usage"].is_null() && end.body.get("diff").is_none(), "{by}: the previous harness turn's usage or diff: {}", end.body);
    }
}

#[test]
fn g4_a_harness_the_table_does_not_have_makes_no_adapter() {
    let dir = tempfile::tempdir().unwrap();
    let l = workriver_sidecar::testing::launch(1, std::path::Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", dir.path());
    let e = workriver_sidecar::adapter::Environment::new(Vec::new());
    let err = workriver_sidecar::adapter::make("nosuch", &l, &e).err().expect("no adapter");
    assert!(err.contains("nosuch"), "{err}");
}


// ---- a start recorded before its first message (delivery.md section 5, "Free") ----------

/// Bound with `m` to do, the harness up and its first `state` sent; the `seq` of that state.
/// Nothing said that the data service recorded it.
fn up_not_recorded(r: &mut Rig, m: Vec<Given>) -> u64 {
    r.step(Input::Connected);
    r.give(m);
    r.frame(FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
    r.sent.iter().rev().find_map(|f| match f { ToDaemon::State { seq, session: Some(_), .. } => Some(*seq), _ => None }).expect("the start's first state")
}

/// The order itself. Red: the prompt written in the step that read "up", before its `state`
/// was even sent.
#[test]
fn the_first_message_is_not_begun_before_the_start_is_recorded() {
    let mut r = Rig::new(1);
    let up = up_not_recorded(&mut r, vec![prompt(M1, 1, "one")]);
    assert_eq!((r.prompt_writes(M1), kept(&r, M1)), (0, "todo".to_owned()));
    // Nor by anything else that happens: another delivery, a word of the harness, a position
    // below the first `state`'s.
    r.give(vec![prompt(M2, 2, "two")]);
    r.harness(json!({"t": "say", "text": "a"}));
    r.frame(FromDaemon::Recorded { seq: up - 1 });
    assert!(prompts(&r).is_empty());
    r.frame(FromDaemon::Recorded { seq: up });
    assert_eq!(prompts(&r), vec![M1]);
    // Said again, it begins nothing again.
    r.frame(FromDaemon::Recorded { seq: up });
    assert_eq!(prompts(&r), vec![M1]);
}

/// The note "cannot be used now" tries a message without being free: not before the record.
#[test]
fn a_try_waits_for_the_record_too() {
    let mut r = Rig::new(1);
    let up = up_not_recorded(&mut r, vec![]);
    r.harness(json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    r.give(vec![prompt(M1, 1, "one")]);
    r.step(Input::Timer(Timer::Minute));
    assert!(prompts(&r).is_empty());
    r.frame(FromDaemon::Recorded { seq: up });
    r.step(Input::Timer(Timer::Minute));
    assert_eq!(prompts(&r), vec![M1]);
}

/// `recorded` lost with its connection: the next binding says it again, once. A position alone
/// says nothing of the start: the data service moves it past a `state` it did not act on.
#[test]
fn a_lost_record_is_said_again_and_a_position_does_not_say_it() {
    let mut r = Rig::new(1);
    let up = up_not_recorded(&mut r, vec![prompt(M1, 1, "one")]);
    r.step(Input::Disconnected);
    r.clear();
    r.step(Input::Connected);
    r.give(vec![prompt(M1, 1, "one")]);
    r.frame(FromDaemon::Events { after: 0 });
    assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::State { seq, .. } if *seq == up)), "the state again");
    r.step(Input::Disconnected);
    r.step(Input::Connected);
    r.give(vec![prompt(M1, 1, "one")]);
    r.frame(FromDaemon::Events { after: up });
    assert!(prompts(&r).is_empty(), "a position is not a record");
    r.frame(FromDaemon::Recorded { seq: up });
    assert_eq!(prompts(&r), vec![M1]);
    // Recorded once is recorded for the whole start, whatever its connection does.
    runs(&mut r, "h1", M1);
    r.give(vec![prompt(M2, 2, "two"), prompt("prompt:m3/human", 3, "three")]);
    r.step(Input::Disconnected);
    runs(&mut r, "h2", M2);
    assert_eq!(prompts(&r), vec![M1, M2, "prompt:m3/human"]);
}

/// A frame is acted on only on a binding: `recorded` before the first `give` begins nothing,
/// which may bring a close or take the message back.
#[test]
fn a_record_said_before_the_first_give_begins_nothing() {
    let mut r = Rig::new(1);
    let up = up_not_recorded(&mut r, vec![prompt(M1, 1, "one")]);
    r.step(Input::Disconnected);
    r.frame(FromDaemon::Recorded { seq: up });
    r.step(Input::Connected);
    r.frame(FromDaemon::Recorded { seq: up });
    assert!(prompts(&r).is_empty(), "not bound");
    r.give(vec![prompt(M1, 1, "one")]);
    assert!(prompts(&r).is_empty(), "nor kept for the binding");
    r.frame(FromDaemon::Events { after: up });
    r.frame(FromDaemon::Recorded { seq: up });
    assert_eq!(prompts(&r), vec![M1]);
}

/// A start that ends before it was recorded leaves/// A start that ends before it was recorded leaves the message to do, and the record of one
/// start is not another's.
#[test]
fn a_message_of_a_start_never_recorded_waits_for_the_next_start_s_record() {
    let dir = workriver_sidecar::testing::output_dir();
    let path = dir.path().join("output.sqlite");
    let mut r = Rig::on(&path, 1);
    let first = up_not_recorded(&mut r, vec![prompt(M1, 1, "one")]);
    ended(&mut r);
    assert_eq!((r.prompt_writes(M1), kept(&r, M1)), (0, "todo".to_owned()));
    drop(r);
    let mut r = Rig::on(&path, 2);
    // The delivery is in the file: no `give` names it.
    let second = up_not_recorded(&mut r, vec![]);
    r.frame(FromDaemon::Recorded { seq: first });
    assert!(prompts(&r).is_empty(), "the first start's record");
    r.frame(FromDaemon::Recorded { seq: second });
    assert_eq!(prompts(&r), vec![M1]);
}

/// N5: a close asks nothing of the record.
#[test]
fn a_close_does_not_wait_for_the_record() {
    let mut r = Rig::new(1);
    up_not_recorded(&mut r, vec![prompt(M1, 1, "one")]);
    r.give(vec![close(1)]);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::EndHarness { .. })));
    assert_eq!((r.prompt_writes(M1), kept(&r, M1)), (0, "todo".to_owned()));
}
