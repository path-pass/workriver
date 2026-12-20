//! The data service's main file at schema version 1 (data.md 6.1). The projects
//! adapter registers the last command on the machine row here. The machine
//! service opens its own unversioned record separately (data.md 6.3).

use super::{Schema, Step, Table, Version};

/// The owners' tables at schema version 1, one line an owner: what each registers with the
/// store and its step, run in this order.
const MODULES: &[(&[Table], Step)] = &[
    (super::access::V1, super::access::v1),
    (super::projects::V1, super::projects::v1),
    (super::work::V1, super::work::v1),
    (super::merges::V1, super::merges::v1),
    (super::agents::V1, super::agents::v1),
    (super::inputs::V1, super::inputs::v1),
    (super::files::V1, super::files::v1),
    (super::chat::V1, super::chat::v1),
    (super::delivery::V1, super::delivery::v1),
];

/// The tables the owners register at version 1.
pub fn tables() -> Vec<Table> {
    MODULES.iter().flat_map(|(t, _)| t.iter().copied()).collect()
}

/// Version 1's step of every owner, in [`MODULES`]' order.
pub fn v1(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    MODULES.iter().try_for_each(|(_, step)| step(conn))
}

/// The owners' schema.
pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: tables(), step: v1 }]).expect("the owners' schema is well formed")
}
