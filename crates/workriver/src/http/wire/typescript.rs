//! The page's wire types, generated from the service's own (docs/design/next/wire.md 2).
//! Every type below is written by ts-rs into one file, `frontend/web/src/next/api/wire.ts`,
//! which is committed. This test writes them again into a folder of its own and compares,
//! byte for byte: a type changed without the file fails here, naming the command that
//! writes the file.

use std::path::{Path, PathBuf};

use ts_rs::{Config, TS};

/// The command that writes the committed file from the types.
const WRITE: &str = "WIRE_WRITE=1 cargo test -p workriver --lib http::wire::typescript";

/// The committed file.
fn committed() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/web/src/next/api/wire.ts")
}

/// Every type of the wire, each with what it names (ts-rs follows those into the same file).
fn export(cfg: &Config) -> Result<(), ts_rs::ExportError> {
    use crate::{agents, delivery, inputs, merges, projects, views, work};
    projects::ProjectState::export_all(cfg)?;
    projects::RepositoryState::export_all(cfg)?;
    projects::MachineState::export_all(cfg)?;
    projects::Size::export_all(cfg)?;
    projects::TodoState::export_all(cfg)?;
    agents::AgentState::export_all(cfg)?;
    merges::RequestState::export_all(cfg)?;
    merges::Way::export_all(cfg)?;
    work::IntentState::export_all(cfg)?;
    work::TeamState::export_all(cfg)?;
    work::LineState::export_all(cfg)?;
    work::Kind::export_all(cfg)?;
    work::TaskState::export_all(cfg)?;
    work::GateResult::export_all(cfg)?;
    work::GateRefusal::export_all(cfg)?;
    work::Level::export_all(cfg)?;
    work::FindingState::export_all(cfg)?;
    work::RecordKind::export_all(cfg)?;
    delivery::Kind::export_all(cfg)?;
    delivery::State::export_all(cfg)?;
    views::said::Word::export_all(cfg)?;
    views::said::TakeBack::export_all(cfg)?;
    inputs::Settled::export_all(cfg)?;
    Ok(())
}

/// The file as the types write it: ts-rs's note, a line naming this test and its command,
/// then the declarations, sorted by ts-rs. Numbers are `number`: `JSON.parse` gives no
/// `bigint`.
fn generated() -> String {
    let dir = tempfile::tempdir().expect("a folder of its own");
    export(&Config::new().with_large_int("number").with_out_dir(dir.path())).expect("ts-rs writes the types");
    let text = std::fs::read_to_string(dir.path().join("wire.ts")).expect("the one file the types are written to");
    let (note, rest) = text.split_once('\n').expect("ts-rs's note is the first line");
    format!("{note}\n// Written by the test `http::wire::typescript`: {WRITE}\n{rest}")
}

#[test]
fn the_committed_file_is_what_the_types_write() {
    let now = generated();
    // The switch is the value 1 and nothing else: any other value is a mistake, said so,
    // never taken for "write" or for "compare".
    match std::env::var_os("WIRE_WRITE") {
        None => {}
        Some(v) if v == "1" => {
            std::fs::write(committed(), &now).expect("the committed file written");
            return;
        }
        Some(v) => panic!("WIRE_WRITE is {v:?}: it writes the file only as 1; unset it to compare"),
    }
    let there = std::fs::read_to_string(committed()).unwrap_or_default();
    assert!(there == now, "{} is not what the wire's types write: run `{WRITE}`", committed().display());
}
