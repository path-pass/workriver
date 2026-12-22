//! Offline, including the exact text given to a new manager.
use crate::guides;

#[derive(Clone, clap::ValueEnum)]
pub enum Name { Manager, Chat }

pub(super) fn text(name: Option<Name>) -> &'static str {
    match name {
        None => "manager\nchat\n",
        Some(Name::Manager) => guides::MANAGER,
        Some(Name::Chat) => guides::CHAT,
    }
}
