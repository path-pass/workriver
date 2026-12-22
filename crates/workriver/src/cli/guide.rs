//! Offline, including the exact text given to each new agent.
use crate::guides;

#[derive(Clone, clap::ValueEnum)]
pub enum Name { Manager, Teamlead, Worker, Chat }

pub(super) fn text(name: Option<Name>) -> &'static str {
    match name {
        None => "manager\nteamlead\nworker\nchat\n",
        Some(Name::Manager) => guides::MANAGER,
        Some(Name::Teamlead) => guides::TEAMLEAD,
        Some(Name::Worker) => guides::WORKER,
        Some(Name::Chat) => guides::CHAT,
    }
}
