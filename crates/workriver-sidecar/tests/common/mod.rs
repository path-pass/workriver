//! What the sidecar's tests share: the crate's `testing` module (the fake harness's adapter,
//! the rig over the real core, requests as the daemon writes them) and the test daemon
//! endpoint. Delivery through the real daemon is tested in `crates/workriver/tests`.
#![allow(dead_code)]

pub mod daemon;

pub use workriver_sidecar::testing::*;

/// The SQL of a file of format 3, as SQLite keeps it, of the released version that wrote them
/// last: no code makes such a file any more.
pub const FORMAT_3: &str = include_str!("../__fixtures__/output/format-3.sql");

/// An empty file of format 3, as that version left it.
pub fn old_file(path: &std::path::Path) -> rusqlite::Connection {
    let c = rusqlite::Connection::open(path).unwrap();
    // SQLite makes its own table for AUTOINCREMENT.
    let schema = FORMAT_3.replace("CREATE TABLE sqlite_sequence(name,seq);\n", "");
    c.execute_batch(&format!("PRAGMA journal_mode = WAL; BEGIN; {schema}
        INSERT INTO meta VALUES ('format', '3'), ('file', '0123456789abcdef0123456789abcdef'); COMMIT;")).unwrap();
    c
}
