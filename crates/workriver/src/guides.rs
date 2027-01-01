//! The start and offline guides are embedded once, with the same bytes at launch and in the CLI.
pub(crate) const MANAGER: &str = concat!(include_str!("../guides/start.md"), "\n", include_str!("../guides/manager.md"));
pub(crate) const TEAMLEAD: &str = concat!(include_str!("../guides/start.md"), "\n", include_str!("../guides/teamlead.md"));
pub(crate) const WORKER: &str = concat!(include_str!("../guides/start.md"), "\n", include_str!("../guides/worker.md"));
pub(crate) const CHAT: &str = include_str!("../guides/chat.md");
pub(crate) const TASK: &str = include_str!("../guides/task.md");
pub(crate) const MANAGER_WORK: &str = include_str!("../guides/manager-work.md");
pub(crate) const PLAN: &str = include_str!("../guides/plan.md");
pub(crate) const REVIEW: &str = include_str!("../guides/review.md");
pub(crate) const MERGE: &str = include_str!("../guides/merge.md");
