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

/// Every type of the wire, each with what it names (ts-rs follows those into the same file):
/// what each route answers, what each route takes, and the states the page reads by name.
fn export(cfg: &Config) -> Result<(), ts_rs::ExportError> {
    use super::super::{agents as a, answer, changes, chat, inputs as i, intents, jobs, needs, outputs, projects as p, put_off, rules, schedules, session, team, todos};
    use super::{Items, Page, agents::*, chat::*, code::*, projects::*, work::*};
    use crate::{delivery, inputs, merges, projects, views, work};
    // What the routes answer.
    answer::RefusalBody::export_all(cfg)?;
    super::super::brief::Brief::export_all(cfg)?;
    Items::<Agent>::export_all(cfg)?;
    Page::<FilePatch>::export_all(cfg)?;
    a::AgentOne::export_all(cfg)?;
    Output::export_all(cfg)?;
    WaitingItem::export_all(cfg)?;
    Processes::export_all(cfg)?;
    MachineProcesses::export_all(cfg)?;
    Load::export_all(cfg)?;
    changes::Opened::export_all(cfg)?;
    changes::Notice::export_all(cfg)?;
    chat::ChatPage::export_all(cfg)?;
    chat::MessageOne::export_all(cfg)?;
    chat::Marked::export_all(cfg)?;
    MessagePage::export_all(cfg)?;
    MessageItems::export_all(cfg)?;
    Resolution::export_all(cfg)?;
    LineDiff::export_all(cfg)?;
    LineCode::export_all(cfg)?;
    WholeFile::export_all(cfg)?;
    i::SweepNow::export_all(cfg)?;
    i::InputOne::export_all(cfg)?;
    i::GateAnswered::export_all(cfg)?;
    i::ApprovalOne::export_all(cfg)?;
    i::RequestWhole::export_all(cfg)?;
    i::ApprovalAnswered::export_all(cfg)?;
    intents::IntentOne::export_all(cfg)?;
    intents::TaskOne::export_all(cfg)?;
    outputs::OutputOne::export_all(cfg)?;
    intents::IntentNow::export_all(cfg)?;
    Intent::export_all(cfg)?;
    TaskRow::export_all(cfg)?;
    TaskDetail::export_all(cfg)?;
    needs::Needs::export_all(cfg)?;
    p::ProjectList::export_all(cfg)?;
    p::ProjectOne::export_all(cfg)?;
    p::Sidebar::export_all(cfg)?;
    p::ProjectMerge::export_all(cfg)?;
    p::Machines::export_all(cfg)?;
    p::ProjectNow::export_all(cfg)?;
    p::RepositoryNow::export_all(cfg)?;
    p::MachineNow::export_all(cfg)?;
    Repository::export_all(cfg)?;
    session::Session::export_all(cfg)?;
    session::Token::export_all(cfg)?;
    session::SignedOut::export_all(cfg)?;
    team::TeamNow::export_all(cfg)?;
    team::LineNow::export_all(cfg)?;
    team::TaskNow::export_all(cfg)?;
    team::FindingNow::export_all(cfg)?;
    team::CommitNow::export_all(cfg)?;
    team::MergeNow::export_all(cfg)?;
    team::AgentNow::export_all(cfg)?;
    todos::Todos::export_all(cfg)?;
    todos::TodoNow::export_all(cfg)?;
    rules::ProjectRules::export_all(cfg)?;
    schedules::ProjectSchedules::export_all(cfg)?;
    schedules::FirstRun::export_all(cfg)?;
    jobs::Jobs::export_all(cfg)?;
    jobs::FolderTried::export_all(cfg)?;
    projects::Proposed::export_all(cfg)?;
    projects::ScheduleProposed::export_all(cfg)?;
    // What the routes take.
    chat::MarkIn::export_all(cfg)?;
    chat::PostIn::export_all(cfg)?;
    i::SweepIn::export_all(cfg)?;
    i::GateIn::export_all(cfg)?;
    i::AnswerIn::export_all(cfg)?;
    intents::IntentIn::export_all(cfg)?;
    intents::EditIn::export_all(cfg)?;
    intents::RankIn::export_all(cfg)?;
    intents::DelegateIn::export_all(cfg)?;
    intents::StartAgainIn::export_all(cfg)?;
    intents::NoteIn::export_all(cfg)?;
    p::ProjectIn::export_all(cfg)?;
    p::ProjectEditIn::export_all(cfg)?;
    p::RepositoryIn::export_all(cfg)?;
    p::RepositoryEditIn::export_all(cfg)?;
    p::MachineIn::export_all(cfg)?;
    crate::link::harnesses::HarnessRequest::export_all(cfg)?;
    p::HarnessAnswer::export_all(cfg)?;
    session::PasswordLogin::export_all(cfg)?;
    team::HandoffIn::export_all(cfg)?;
    team::LineIn::export_all(cfg)?;
    team::LineEditIn::export_all(cfg)?;
    team::TaskIn::export_all(cfg)?;
    team::TaskEditIn::export_all(cfg)?;
    team::AssignIn::export_all(cfg)?;
    team::WorkerIn::export_all(cfg)?;
    team::FindingIn::export_all(cfg)?;
    team::DeliverIn::export_all(cfg)?;
    team::EvidenceIn::export_all(cfg)?;
    team::NoteIn::export_all(cfg)?;
    team::UnlinkIn::export_all(cfg)?;
    team::DropIn::export_all(cfg)?;
    team::DecideIn::export_all(cfg)?;
    team::RequestIn::export_all(cfg)?;
    team::DoneIn::export_all(cfg)?;
    team::StopIn::export_all(cfg)?;
    team::CloseIn::export_all(cfg)?;
    todos::TodoIn::export_all(cfg)?;
    put_off::PutOffs::export_all(cfg)?;
    put_off::TogetherIn::export_all(cfg)?;
    put_off::TogetherOut::export_all(cfg)?;
    put_off::DropIn::export_all(cfg)?;
    todos::EditIn::export_all(cfg)?;
    rules::RulesIn::export_all(cfg)?;
    rules::RulesProposeIn::export_all(cfg)?;
    schedules::ScheduleIn::export_all(cfg)?;
    schedules::ScheduleEditIn::export_all(cfg)?;
    schedules::RunNowIn::export_all(cfg)?;
    schedules::ScheduleProposeIn::export_all(cfg)?;
    jobs::BackupIn::export_all(cfg)?;
    jobs::BackupEditIn::export_all(cfg)?;
    jobs::BackupNowIn::export_all(cfg)?;
    jobs::FolderIn::export_all(cfg)?;
    todos::RankIn::export_all(cfg)?;
    // The states, each read by name.
    projects::ProjectState::export_all(cfg)?;
    projects::RepositoryState::export_all(cfg)?;
    projects::MachineState::export_all(cfg)?;
    projects::Size::export_all(cfg)?;
    projects::TodoState::export_all(cfg)?;
    crate::agents::AgentState::export_all(cfg)?;
    merges::RequestState::export_all(cfg)?;
    merges::Way::export_all(cfg)?;
    crate::work::CommitLinked::export_all(cfg)?;
    work::IntentState::export_all(cfg)?;
    work::TeamState::export_all(cfg)?;
    work::LineState::export_all(cfg)?;
    work::Kind::export_all(cfg)?;
    work::TaskState::export_all(cfg)?;
    work::GateResult::export_all(cfg)?;
    work::GateOption::export_all(cfg)?;
    work::GateRefusal::export_all(cfg)?;
    work::Level::export_all(cfg)?;
    work::Suggested::export_all(cfg)?;
    work::FindingState::export_all(cfg)?;
    work::Decider::export_all(cfg)?;
    work::RecordKind::export_all(cfg)?;
    delivery::Kind::export_all(cfg)?;
    delivery::State::export_all(cfg)?;
    views::said::Word::export_all(cfg)?;
    views::said::TakeBack::export_all(cfg)?;
    views::agent::Situation::export_all(cfg)?;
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
