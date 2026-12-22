//! Offline, including the exact text given to each new agent.
use clap::ValueEnum;
use crate::guides;

#[derive(Clone, ValueEnum)]
pub enum Name { Manager, Teamlead, Worker, Chat, Task, ManagerWork, Plan, Review, Merge }

pub(super) fn text(name: Option<Name>) -> String {
    match name {
        None => return Name::value_variants().iter()
            .map(|n| format!("{}\n", n.to_possible_value().unwrap().get_name())).collect(),
        Some(Name::Manager) => guides::MANAGER,
        Some(Name::Teamlead) => guides::TEAMLEAD,
        Some(Name::Worker) => guides::WORKER,
        Some(Name::Chat) => guides::CHAT,
        Some(Name::Task) => guides::TASK,
        Some(Name::ManagerWork) => guides::MANAGER_WORK,
        Some(Name::Plan) => guides::PLAN,
        Some(Name::Review) => guides::REVIEW,
        Some(Name::Merge) => guides::MERGE,
    }.to_owned()
}
