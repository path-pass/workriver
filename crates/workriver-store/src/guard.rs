//! What the store keeps on its write connection while a write's closure runs.
//!
//! - SQLite's update hook notes the table of each row of `main` a statement inserts, updates
//!   or deletes: what a write changed reaches the store's commit hook from that (code.md
//!   4.5). The note is emptied when a write begins, handed on at its commit, and dropped with
//!   a rollback. It may say more than changed, never less: an `UPDATE` that writes the values
//!   a row has is noted, and so is a row changed under a savepoint that is rolled back. SQLite
//!   does not call the hook for a `WITHOUT ROWID` table nor for a row a `REPLACE` conflict
//!   deletes (the check at open refuses both in a registered table), nor for a `DELETE` with
//!   no `WHERE`, which SQLite may carry out by truncating the table (the statements of the
//!   next code are held to a `WHERE` by a source test).
//! - A commit hook turns any commit while the closure runs into a rollback, and a rollback
//!   hook remembers a rollback even if later statements start another transaction. Both are
//!   for SQLite's own ending of the transaction (a full disk), which the closure might not
//!   notice: such a write fails as [`Error::TransactionLost`], never half committed. They
//!   are not a guard against the closure's SQL.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::Connection;

use crate::error::{Error, Result};

/// Installed once on the write connection; on only while a write's closure runs.
pub(crate) struct Guard {
    on: Arc<AtomicBool>,
    rolled_back: Arc<AtomicBool>,
    /// The tables of `main` whose rows the running write changed, in the order first changed.
    changed: Arc<Mutex<Vec<String>>>,
}

impl Guard {
    pub(crate) fn install(conn: &mut Connection) -> Result<Guard> {
        let on = Arc::new(AtomicBool::new(false));
        let changed = Arc::new(Mutex::new(Vec::new()));
        let (seen, noted) = (Arc::clone(&on), Arc::clone(&changed));
        conn.update_hook(Some(move |_, db: &str, table: &str, _| {
            if seen.load(Ordering::Relaxed) && db == "main" {
                let mut changed = noted.lock().unwrap_or_else(PoisonError::into_inner);
                if !changed.iter().any(|t| t == table) {
                    changed.push(table.to_string());
                }
            }
        }))?;
        let seen = Arc::clone(&on);
        conn.commit_hook(Some(move || seen.load(Ordering::Relaxed)))?;
        let rolled_back = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&rolled_back);
        conn.rollback_hook(Some(move || seen.store(true, Ordering::Relaxed)))?;
        Ok(Guard { on, rolled_back, changed })
    }

    /// Runs a write's closure `f` with the guard on, its note emptied first; it is off again
    /// however `f` ends.
    pub(crate) fn around<T, E: From<Error>>(&self, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        struct Off<'a>(&'a AtomicBool);
        impl Drop for Off<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
            }
        }
        self.changed.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.on.store(true, Ordering::Relaxed);
        let _off = Off(&self.on);
        self.without_rollback(f)
    }

    /// The tables the last write changed, taken out of the note.
    pub(crate) fn take_changed(&self) -> Vec<String> {
        std::mem::take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// A full rollback invalidates the closure even if it starts a replacement transaction.
    pub(crate) fn without_rollback<T, E: From<Error>>(&self, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        self.rolled_back.store(false, Ordering::Relaxed);
        let out = f()?;
        if self.rolled_back.load(Ordering::Relaxed) {
            return Err(Error::TransactionLost.into());
        }
        Ok(out)
    }
}
