//! Offline, including the exact text given to a new manager.
pub(crate) const MANAGER: &str = concat!(include_str!("../../guides/start.md"), "\n", include_str!("../../guides/manager.md"));

#[derive(Clone, clap::ValueEnum)]
pub enum Name { Manager, Chat }

pub(super) fn text(name: Option<Name>) -> &'static str {
    match name {
        None => "manager\nchat\n",
        Some(Name::Manager) => MANAGER,
        Some(Name::Chat) => include_str!("../../guides/chat.md"),
    }
}
