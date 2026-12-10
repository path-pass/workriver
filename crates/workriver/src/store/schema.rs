//! The schema of the next model's one database: every owner's tables at schema version 1,
//! chat's part and delivery's (data.md 6.1), assembled from their adapters in the store.

use super::{Schema, Step, Table, Version};

/// The modules' tables at schema version 1, one line a module: what each registers with the
/// store and its step. Chat's and delivery's are parts of their own ([`schema`]).
const MODULES: &[(&[Table], Step)] = &[
    (super::access::V1, super::access::v1),
    (super::projects::V1, super::projects::v1),
    (super::work::V1, super::work::v1),
    (super::merges::V1, super::merges::v1),
    (super::agents::V1, super::agents::v1),
    (super::inputs::V1, super::inputs::v1),
    (super::files::V1, super::files::v1),
];

/// The tables the modules register at version 1.
pub fn tables() -> Vec<Table> {
    MODULES.iter().flat_map(|(t, _)| t.iter().copied()).collect()
}

/// Version 1's step of every module, in [`MODULES`]' order.
pub fn v1(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    MODULES.iter().try_for_each(|(_, step)| step(conn))
}

/// The modules' schema: each module's tables, chat's part and delivery's.
pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: tables(), step: v1 }])
        .and_then(|s| s.with_part(super::chat::part()))
        .and_then(|s| s.with_part(super::delivery::part()))
        .expect("the modules' schema is well formed")
}
