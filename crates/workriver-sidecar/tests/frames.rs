//! The frames as JSON fixtures (sidecar.md 14.1, N2.1): every fixture decodes as its side
//! reads it and encodes back to the same JSON; what a side does not know is handled by 3.2's
//! table, and a delivery frame by the rule of reading (3.4; `protocol`'s module comment).

mod common;

use std::path::{Path, PathBuf};

use common::*;
use serde_json::Value;
use workriver_sidecar::protocol::{Decoded, Entry, EntryResult, EntryState, FromDaemon, Given, ToDaemon};

fn dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames").join(name)
}

fn fixtures(name: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = std::fs::read_dir(dir(name))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| (p.file_stem().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty());
    out
}

fn fixture(side: &str, name: &str) -> String {
    std::fs::read_to_string(dir(side).join(format!("{name}.json"))).unwrap()
}

fn same(a: &str, b: &str) -> bool {
    serde_json::from_str::<Value>(a).unwrap() == serde_json::from_str::<Value>(b).unwrap()
}

#[test]
fn every_frame_a_sidecar_sends_reads_back_as_written() {
    for (name, text) in fixtures("to_daemon") {
        match ToDaemon::decode(&text) {
            Decoded::Known(f) => assert!(same(&f.encode(), &text), "{name}: {} != {text}", f.encode()),
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn every_frame_a_daemon_sends_reads_back_as_written() {
    for (name, text) in fixtures("from_daemon") {
        match FromDaemon::decode(&text) {
            Decoded::Known(f) => assert!(same(&f.encode(), &text), "{name}: {} != {text}", f.encode()),
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn the_daemon_moves_past_what_it_does_not_know_by_its_seq() {
    for (name, seq) in [("to_daemon_unknown_method", 80), ("to_daemon_unknown_state", 81)] {
        assert_eq!(ToDaemon::decode(&fixture("unknown", name)), Decoded::Unknown { method: serde_json::from_str::<Value>(&fixture("unknown", name)).unwrap()["method"].as_str().map(str::to_owned), seq: Some(seq) }, "{name}");
    }
}

#[test]
fn the_sidecar_handles_what_it_does_not_know_by_the_table() {
    assert!(matches!(FromDaemon::decode(&fixture("unknown", "from_daemon_unknown_method")), Decoded::Unknown { .. }));
    let Decoded::Known(FromDaemon::Events { after: 44 }) = FromDaemon::decode(&fixture("unknown", "from_daemon_unknown_field")) else { panic!() };
}

#[test]
fn a_refusal_this_version_cannot_read_whole_is_still_a_refusal() {
    let Decoded::Known(f) = FromDaemon::decode(&fixture("unknown", "from_daemon_refused_unreadable")) else { panic!() };
    assert_eq!(f, FromDaemon::Refused { reason: r#"{"code":"protocol"}"#.into() });
}

#[test]
fn the_core_sends_frames_of_the_fixtures_shape() {
    // What the core sends decodes as the daemon reads it, method by method.
    let mut r = Rig::new(2);
    r.up();
    r.give(vec![prompt("prompt:m12/manager", 2, "quick")]);
    r.harness(serde_json::json!({"t": "started", "turn": "h1"}));
    r.harness(serde_json::json!({"t": "echo", "id": "prompt:m12/manager", "turn": "h1"}));
    r.harness(serde_json::json!({"t": "output", "turn": "h1", "text": "hi"}));
    r.harness(serde_json::json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert!(r.sent.iter().any(|f| serde_json::from_str::<Value>(&f.encode()).unwrap()["method"] == "entry"), "no entry sent");
    for f in &r.sent {
        assert_eq!(ToDaemon::decode(&f.encode()), Decoded::Known(f.clone()));
    }
    let methods: Vec<String> = fixtures("to_daemon").into_iter().map(|(_, t)| serde_json::from_str::<Value>(&t).unwrap()["method"].as_str().unwrap().to_owned()).collect();
    for f in &r.sent {
        let m = serde_json::from_str::<Value>(&f.encode()).unwrap()["method"].as_str().unwrap().to_owned();
        assert!(methods.contains(&m), "{m} has no fixture");
    }
}

/// The rule of reading (sidecar.md 3.2, 3.4): a delivery of a kind this build does not have
/// is read, its `kind` as text and its `what` as it came; the core ends its entry
/// `cannot_read`, never the frame.
#[test]
fn a_give_of_a_kind_this_build_does_not_have_is_read_as_it_came() {
    let Decoded::Known(FromDaemon::Give { deliveries }) = FromDaemon::decode(&fixture("give", "unknown_kind")) else { panic!() };
    assert_eq!(deliveries, vec![Given { id: "order:o20".into(), kind: "rewind".into(), what: serde_json::json!({"rewind": {"generation": 2, "to": 5}}), order_no: 1000, no: 50, void: false, begun: false }]);
}

/// A field this build does not have, of the frame or of a delivery or inside its `what`, is
/// ignored by the struct and kept in the raw `what`.
#[test]
fn a_give_with_a_field_this_build_does_not_have_is_read_without_it() {
    let Decoded::Known(FromDaemon::Give { deliveries }) = FromDaemon::decode(&fixture("give", "extra_field")) else { panic!() };
    assert_eq!(deliveries.len(), 1);
    assert_eq!((deliveries[0].id.as_str(), deliveries[0].kind.as_str()), ("prompt:m21/manager", "prompt"));
    assert_eq!(deliveries[0].what, serde_json::json!({"prompt": {"text": "hi", "lang": "en"}}));
}

/// An entry's `reason` is text to the data service: one it does not know is read.
#[test]
fn an_entry_with_a_reason_this_build_does_not_have_is_read_with_it() {
    let Decoded::Known(ToDaemon::Entry(e)) = ToDaemon::decode(&fixture("entry", "unknown_reason")) else { panic!() };
    assert_eq!(e, Entry { id: "order:o22".into(), state: EntryState::Ended, result: Some(EntryResult::NotDone), reason: Some("sandboxed".into()), generation: Some(3), turn: Some(1) });
    assert_eq!(ToDaemon::Entry(e).seq(), None, "an entry is not an event");
}
