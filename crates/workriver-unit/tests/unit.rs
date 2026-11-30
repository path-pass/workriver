//! What the crate promises by itself: a machine id has one spelling, and a fault says its
//! kind and what happened.

use workriver_unit::{AgentId, Fault, FaultKind, IntentId, MachineId, MessageId, ProjectId, Side};

const A: &str = "0193a000-0000-7000-8000-00000000000a";

#[test]
fn a_machine_id_is_a_lower_case_uuid_in_one_spelling() {
    let a = MachineId::parse(A).unwrap();
    assert_eq!(a.as_str(), A);
    for bad in ["", "hub", "P", "0193A000-0000-7000-8000-00000000000A", "0193a000000070008000000000000000000a", "0193a000-0000-7000-8000-00000000000a "] {
        let e = MachineId::parse(bad).unwrap_err();
        assert_eq!(e.given(), bad, "the error keeps what it was given");
        assert!(e.to_string().contains("machine id"), "{e}");
    }
}

#[test]
fn a_rejected_machine_id_keeps_only_a_bounded_diagnostic() {
    let bad = "界".repeat(4096);
    let e = MachineId::parse(&bad).unwrap_err();
    assert!(e.given().chars().count() <= 64);
    assert!(e.given().ends_with('…'));
    assert!(format!("{e:?}").len() < 256);
}

#[test]
fn a_side_names_a_machine_by_its_id() {
    let a = MachineId::parse(A).unwrap();
    assert_eq!(Side::Machine(a.clone()), Side::Machine(a));
    assert_ne!(Side::Project, Side::Machine(MachineId::parse(A).unwrap()));
}

#[test]
fn a_fault_shows_its_kind_and_detail() {
    let f = Fault::new(FaultKind::Unavailable, "the database is busy");
    assert_eq!((f.kind, f.detail.as_str()), (FaultKind::Unavailable, "the database is busy"));
    assert_eq!(f.to_string(), "unavailable: the database is busy");
    assert_eq!(Fault::new(FaultKind::Broken, "x").to_string(), "broken: x");
    assert_eq!(Fault::new(FaultKind::Refused, "x").to_string(), "refused: x");
    let _: &dyn std::error::Error = &f;
}

#[test]
fn the_record_ids_have_one_spelling_and_say_what_they_are() {
    let id = "0193a000-0000-7000-8000-00000000000a";
    assert_eq!(AgentId::parse(id).unwrap().as_str(), id);
    assert_eq!(MessageId::parse(id).unwrap().to_string(), id);
    assert_eq!(ProjectId::parse(id).unwrap(), ProjectId::parse(id).unwrap());
    assert!(IntentId::parse(id).is_ok());
    let e = MessageId::parse("0193A000-0000-7000-8000-00000000000A").unwrap_err();
    assert!(e.to_string().contains("message id"), "{e}");
    assert!(AgentId::parse("a-worker").unwrap_err().to_string().contains("agent id"));
    let e = IntentId::parse(&"x".repeat(4096)).unwrap_err();
    assert!(e.given().chars().count() <= 64 && e.given().ends_with('…'));
}
