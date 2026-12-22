//! Offline, including the exact text given to each new agent.
use crate::guides;

#[derive(Clone, clap::ValueEnum)]
pub enum Name { Manager, Teamlead, Worker, Chat, Task, ManagerWork, Plan, Review, Merge }

pub(super) fn text(name: Option<Name>) -> &'static str {
    match name {
        None => "manager\nteamlead\nworker\nchat\ntask\nmanager-work\nplan\nreview\nmerge\n",
        Some(Name::Manager) => guides::MANAGER,
        Some(Name::Teamlead) => guides::TEAMLEAD,
        Some(Name::Worker) => guides::WORKER,
        Some(Name::Chat) => guides::CHAT,
        Some(Name::Task) => guides::TASK,
        Some(Name::ManagerWork) => guides::MANAGER_WORK,
        Some(Name::Plan) => guides::PLAN,
        Some(Name::Review) => guides::REVIEW,
        Some(Name::Merge) => guides::MERGE,
    }
}
