//! The SQLite adapter of `inputs`: the only code of `inputs` that names the store, SQL, a
//! table or a column. It creates and registers `approval`, `approval_answer`, `gate_answer`
//! and `sweep` (inputs.md section 2). A gate answer and a sweep carry their receipt in their
//! own columns (inputs.md 1.1); an answer's order number, start and request are its
//! delivery's, and no row but a sweep names a machine.

use workriver_store::rusqlite::{Connection, Result as SqlResult};
use workriver_store::{Sqlite, Table};

use super::store::{Own, Port};

const APPROVAL: Table = Table {
    name: "approval",
    columns: &[
        "id", "created_at", "updated_at", "agent_id", "generation", "request", "turn", "source", "kind", "summary", "why", "why_kind", "shape", "offer", "state",
        "settled_how", "card",
    ],
    key: &["id"],
};
const APPROVAL_ANSWER: Table = Table { name: "approval_answer", columns: &["id", "created_at", "updated_at", "approval_id", "option", "answer"], key: &["id"] };
const GATE_ANSWER: Table = Table { name: "gate_answer", columns: &["id", "created_at", "updated_at", "task_id", "result", "text", "progress", "reason"], key: &["id"] };
const SWEEP: Table = Table { name: "sweep", columns: &["id", "created_at", "updated_at", "machine_id", "processes", "progress", "result", "detail"], key: &["id"] };

/// The tables `inputs` registers at schema version 1.
pub const V1: &[Table] = &[APPROVAL, APPROVAL_ANSWER, GATE_ANSWER, SWEEP];

/// Schema version 1 of `inputs`' tables. `offer` is a request's options or its form, as JSON,
/// by `shape`; a sweep's `processes` and `result` are JSON lists.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE approval(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            agent_id TEXT NOT NULL, generation INTEGER NOT NULL, request INTEGER NOT NULL, turn INTEGER NOT NULL,
            source TEXT, kind TEXT NOT NULL, summary TEXT NOT NULL, why TEXT, why_kind TEXT,
            shape TEXT NOT NULL, offer TEXT NOT NULL, state TEXT NOT NULL, settled_how TEXT, card TEXT NOT NULL);
         CREATE UNIQUE INDEX approval_request ON approval(agent_id, generation, request);
         CREATE INDEX approval_pending ON approval(agent_id) WHERE state = 'pending';
         CREATE TABLE approval_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            approval_id TEXT NOT NULL, option TEXT, answer TEXT);
         CREATE INDEX approval_answer_of ON approval_answer(approval_id, id);
         CREATE TABLE gate_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, result TEXT NOT NULL, text TEXT, progress TEXT NOT NULL, reason TEXT);
         CREATE INDEX gate_answer_task ON gate_answer(task_id, id);
         CREATE TABLE sweep(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            machine_id TEXT NOT NULL, processes TEXT NOT NULL, progress TEXT NOT NULL, result TEXT, detail TEXT);
         CREATE INDEX sweep_owed ON sweep(machine_id, id) WHERE progress = 'accepted';",
    )
}

impl Port for Sqlite {
    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(V1, tables) {
                f();
            }
        });
    }
}
