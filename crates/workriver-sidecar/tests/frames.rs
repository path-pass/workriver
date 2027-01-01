//! The frames as JSON fixtures (sidecar.md 14.1, N2.1): every fixture decodes as its side
//! reads it and encodes back to the same JSON; a frame of another protocol does not decode
//! (3.2), and a delivery frame is read by the rule of reading (3.4; `protocol`'s module
//! comment).

mod common;

use std::path::{Path, PathBuf};

use common::*;
use serde_json::Value;
use workriver_sidecar::protocol::{Background, Entry, EntryResult, EntryState, FromDaemon, Given, ToDaemon};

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
        let f = ToDaemon::decode(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(same(&f.encode(), &text), "{name}: {} != {text}", f.encode());
    }
}

#[test]
fn every_frame_a_daemon_sends_reads_back_as_written() {
    for (name, text) in fixtures("from_daemon") {
        let f = FromDaemon::decode(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(same(&f.encode(), &text), "{name}: {} != {text}", f.encode());
    }
}

/// A method or a value not in this protocol, an `entry` ended with no `result`, or a
/// `refused` whose reason is not text, is no frame of this build: it does not decode, on
/// either side (3.2). What each side then does is its connection's end (the host's reader;
/// the data service's entry).
#[test]
fn a_frame_of_another_protocol_does_not_decode() {
    for (name, text) in fixtures("undecodable") {
        if name.starts_with("to_daemon") {
            assert!(ToDaemon::decode(&text).is_err(), "{name}");
        } else {
            assert!(FromDaemon::decode(&text).is_err(), "{name}");
        }
    }
}

/// 3.2: a first frame's protocol is read by itself. A hello of another protocol that does not
/// decode as this build's still names its number; every hello of this build names this one;
/// any other frame names none.
#[test]
fn a_hello_s_protocol_is_read_before_the_hello() {
    for (name, text) in fixtures("other_protocol") {
        assert!(ToDaemon::decode(&text).is_err(), "{name}: not this build's hello");
        assert_eq!(workriver_sidecar::protocol::hello_protocol(&text), Some(999), "{name}");
    }
    for (name, text) in fixtures("to_daemon") {
        let want = matches!(ToDaemon::decode(&text).unwrap(), ToDaemon::Hello(_)).then_some(workriver_sidecar::protocol::PROTOCOL);
        assert_eq!(workriver_sidecar::protocol::hello_protocol(&text), want, "{name}");
    }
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
        assert_eq!(&ToDaemon::decode(&f.encode()).unwrap(), f);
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
    let Ok(FromDaemon::Give { deliveries }) = FromDaemon::decode(&fixture("give", "unknown_kind")) else { panic!() };
    assert_eq!(deliveries, vec![Given { id: "order:o20".into(), kind: "rewind".into(), what: serde_json::json!({"rewind": {"generation": 2, "to": 5}}), order_no: 1000, no: 50, void: false, begun: false }]);
}

/// A field this build does not have, of the frame or of a delivery or inside its `what`, is
/// ignored by the struct and kept in the raw `what`.
#[test]
fn a_give_with_a_field_this_build_does_not_have_is_read_without_it() {
    let Ok(FromDaemon::Give { deliveries }) = FromDaemon::decode(&fixture("give", "extra_field")) else { panic!() };
    assert_eq!(deliveries.len(), 1);
    assert_eq!((deliveries[0].id.as_str(), deliveries[0].kind.as_str()), ("prompt:m21/manager", "prompt"));
    assert_eq!(deliveries[0].what, serde_json::json!({"prompt": {"text": "hi", "lang": "en"}}));
}

/// An entry's `reason` is text to the data service: one it does not know is read.
#[test]
fn an_entry_with_a_reason_this_build_does_not_have_is_read_with_it() {
    let Ok(ToDaemon::Entry(e)) = ToDaemon::decode(&fixture("entry", "unknown_reason")) else { panic!() };
    assert_eq!(e, Entry { id: "order:o22".into(), state: EntryState::Ended { result: EntryResult::NotDone, reason: Some("sandboxed".into()) }, generation: Some(3), turn: Some(1) });
    assert_eq!(ToDaemon::Entry(e).seq(), None, "an entry is not an event");
}

/// Every frame of both directions, one of each method and of each value of each enumeration
/// a frame carries (`testing::every_report`, `testing::every_order`, walked by matches with
/// no wildcard: a variant added does not compile until it has its sample), decodes on its
/// side as it was encoded.
#[test]
fn every_frame_of_both_directions_reads_back_as_it_was_written() {
    let reports = workriver_sidecar::testing::every_report();
    for f in &reports {
        assert_eq!(&ToDaemon::decode(&f.encode()).unwrap_or_else(|e| panic!("{f:?}: {e}")), f);
    }
    let orders = workriver_sidecar::testing::every_order();
    for f in &orders {
        assert_eq!(&FromDaemon::decode(&f.encode()).unwrap_or_else(|e| panic!("{f:?}: {e}")), f);
    }
    // Every method has its fixture, as both sides' tests read them.
    let method = |t: &str| serde_json::from_str::<Value>(t).unwrap()["method"].as_str().unwrap().to_owned();
    let fixed: Vec<String> = fixtures("to_daemon").iter().chain(fixtures("from_daemon").iter()).map(|(_, t)| method(t)).collect();
    for m in reports.iter().map(ToDaemon::encode).chain(orders.iter().map(FromDaemon::encode)).map(|t| method(&t)) {
        assert!(fixed.contains(&m), "{m} has no fixture");
    }
}

/// The background a `hello` and a `head` carry when `value` is sent as theirs; both read it the
/// same way.
fn background(value: Value) -> Option<Background> {
    let [hello, head] = ["hello_background", "head_background"].map(|name| {
        let mut f: Value = serde_json::from_str(&fixture("to_daemon", name)).unwrap();
        f["params"]["background"] = value.clone();
        match ToDaemon::decode(&f.to_string()).unwrap() {
            ToDaemon::Hello(h) => h.background,
            ToDaemon::Head { background, .. } => background,
            f => panic!("{f:?}"),
        }
    });
    assert_eq!(hello, head);
    head
}

/// What is read of a background command is its first line with text, at most 200 characters of
/// it, whatever was sent (sidecar.md 3.3); reading it again changes nothing.
#[test]
fn a_background_command_s_text_is_one_bounded_line() {
    let read = |text: &str| background(serde_json::json!({"text": text, "count": 3})).map(|b| (b.text().to_owned(), b.count()));
    assert_eq!(read("sleep 5"), Some(("sleep 5".into(), 3)));
    assert_eq!(read("\n \t\r\n  make all  \nsecond"), Some(("make all".into(), 3)));
    let (whole, longer) = ("界".repeat(200), "界".repeat(201));
    let cut = format!("{whole}…");
    assert_eq!(read(&whole), Some((whole.clone(), 3)));
    assert_eq!(read(&longer), Some((cut.clone(), 3)));
    assert_eq!(read(&cut), Some((cut.clone(), 3)), "cut once");
    assert_eq!(Background::new(&longer, 3).unwrap().text(), cut, "where it is made, as where it is read");
}

/// Nothing to show is none: no command, or no text of one; and so is a frame without the field,
/// as an older sidecar sends it.
#[test]
fn a_background_with_no_command_or_no_text_is_none() {
    for none in [serde_json::json!({"text": "sleep 5", "count": 0}), serde_json::json!({"text": " \n\t ", "count": 2}), serde_json::json!({"text": "", "count": 1}), Value::Null] {
        assert_eq!(background(none.clone()), None, "{none}");
    }
    for name in ["hello", "head"] {
        match ToDaemon::decode(&fixture("to_daemon", name)).unwrap() {
            ToDaemon::Hello(h) => assert_eq!(h.background, None),
            ToDaemon::Head { background, .. } => assert_eq!(background, None),
            f => panic!("{f:?}"),
        }
    }
}
