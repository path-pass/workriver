//! What the caller's code may do on the write connection. It is a guard against mistakes in
//! the SQL of trusted code, which would otherwise turn into a silent loss of sync; it is not
//! a boundary against hostile code in the same process.
//!
//! While the caller's code runs (a write's closure, an apply's verification):
//! - SQLite's authorizer refuses, when a statement is prepared: ending the transaction
//!   (`COMMIT`, `ROLLBACK`, `END`), any change of the schema, `ATTACH`/`DETACH`, setting a
//!   pragma, and writing the store's own tables (`meta`, `packet`, `stream_progress`). In a
//!   verification it also refuses `INSERT`, `UPDATE`, `DELETE` and savepoints.
//! - The prepared-statement cache is emptied when the guard turns on, so a statement
//!   prepared earlier (by a migration step) is prepared again and asked again.
//! - A commit hook turns any commit into a rollback: also the commit of a statement run
//!   after SQLite rolled the transaction back by itself (a full disk), which the caller's
//!   code might not notice. A rollback hook remembers the loss even if later statements
//!   start another transaction.
//!
//! The authorizer also notes, in a write, each table of `main` a statement may write: the
//! local tables a write changed reach the commit hook from that (code.md 4.5). It is noted
//! when the statement is prepared, so it may name a table no row of which changed; a notice
//! may say more than changed, never less.
//!
//! `SAVEPOINT`, `RELEASE` and `ROLLBACK TO` are allowed in a write: inside the store's
//! transaction a release never commits (and the commit hook would refuse it), and the
//! session builds its changeset from each row's first and present values (SQLite's
//! `sessionGenerateChangeset`), so a rolled-back savepoint leaves nothing in the packet.
//!
//! Not covered: Rust calls on the `rusqlite::Connection` the caller is handed that need no
//! SQL statement (registering functions, collations or hooks that take `&self`, changing a
//! limit or a `db_config`), and statements of a function the caller registered itself.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

use crate::error::{Error, Result};
use crate::local::OWN_TABLES;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Mode {
    /// The store's own code runs.
    Off = 0,
    /// A write's closure runs.
    Write = 1,
    /// An apply's verification runs: it reads only.
    Read = 2,
}

/// Installed once on the write connection; on only while the caller's code runs.
pub(crate) struct Guard {
    mode: Arc<AtomicU8>,
    rolled_back: Arc<AtomicBool>,
    /// The tables of `main` the statements of the last write may write, in the order seen.
    written: Arc<Mutex<Vec<String>>>,
}

impl Guard {
    pub(crate) fn install(conn: &mut Connection) -> Result<Guard> {
        let mode = Arc::new(AtomicU8::new(Mode::Off as u8));
        let written = Arc::new(Mutex::new(Vec::new()));
        let (seen, noted) = (Arc::clone(&mode), Arc::clone(&written));
        conn.authorizer(Some(move |ctx: AuthContext<'_>| {
            let mode = seen.load(Ordering::Relaxed);
            if mode != Mode::Off as u8 && refused(&ctx.action, mode == Mode::Read as u8) {
                return Authorization::Deny;
            }
            if mode == Mode::Write as u8 {
                note_write(&noted, &ctx);
            }
            Authorization::Allow
        }))?;
        let seen = Arc::clone(&mode);
        conn.commit_hook(Some(move || seen.load(Ordering::Relaxed) != Mode::Off as u8))?;
        let rolled_back = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&rolled_back);
        conn.rollback_hook(Some(move || seen.store(true, Ordering::Relaxed)))?;
        Ok(Guard { mode, rolled_back, written })
    }

    /// The tables of `main` the last write's statements may write; emptied by the next.
    pub(crate) fn written(&self) -> Vec<String> {
        self.written.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Runs the caller's `f` with the guard in `mode`; it is off again however `f` ends.
    pub(crate) fn around<T, E: From<Error>>(&self, conn: &Connection, mode: Mode, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        struct Off<'a>(&'a AtomicU8);
        impl Drop for Off<'_> {
            fn drop(&mut self) {
                self.0.store(Mode::Off as u8, Ordering::Relaxed);
            }
        }
        conn.flush_prepared_statement_cache();
        if mode == Mode::Write {
            self.written.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
        self.mode.store(mode as u8, Ordering::Relaxed);
        let _off = Off(&self.mode);
        self.without_rollback(f)
    }

    /// A full rollback invalidates the callback even if it starts a replacement transaction.
    pub(crate) fn without_rollback<T, E: From<Error>>(&self, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        self.rolled_back.store(false, Ordering::Relaxed);
        let out = f()?;
        if self.rolled_back.load(Ordering::Relaxed) {
            return Err(Error::TransactionLost.into());
        }
        Ok(out)
    }
}

fn note_write(written: &Mutex<Vec<String>>, ctx: &AuthContext<'_>) {
    let table = match ctx.action {
        AuthAction::Insert { table_name } | AuthAction::Delete { table_name } | AuthAction::Update { table_name, .. } => table_name,
        _ => return,
    };
    if ctx.database_name.is_some_and(|d| d != "main") || table.starts_with("sqlite_") {
        return;
    }
    let mut written = written.lock().unwrap_or_else(PoisonError::into_inner);
    if !written.iter().any(|t| t == table) {
        written.push(table.to_string());
    }
}

/// Pragmas that take an argument and only describe (the session extension asks `table_info`).
const DESCRIBING: [&str; 7] = ["table_info", "table_xinfo", "table_list", "index_list", "index_info", "index_xinfo", "foreign_key_list"];

fn refused(action: &AuthAction, read_only: bool) -> bool {
    use AuthAction::*;
    let own = |t: &str| OWN_TABLES.iter().any(|o| o.eq_ignore_ascii_case(t));
    match action {
        Transaction { .. } | Attach { .. } | Detach { .. } | AlterTable { .. } => true,
        CreateIndex { .. } | CreateTable { .. } | CreateTempIndex { .. } | CreateTempTable { .. } | CreateTempTrigger { .. } => true,
        CreateTempView { .. } | CreateTrigger { .. } | CreateView { .. } | CreateVtable { .. } => true,
        DropIndex { .. } | DropTable { .. } | DropTempIndex { .. } | DropTempTable { .. } | DropTempTrigger { .. } => true,
        DropTempView { .. } | DropTrigger { .. } | DropView { .. } | DropVtable { .. } => true,
        Pragma { pragma_name, pragma_value } => pragma_value.is_some() && !DESCRIBING.contains(&pragma_name.to_ascii_lowercase().as_str()),
        Insert { table_name } | Delete { table_name } | Update { table_name, .. } => read_only || own(table_name),
        Savepoint { .. } => read_only,
        _ => false,
    }
}
