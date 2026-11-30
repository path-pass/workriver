//! What the caller's code may not do on the write connection: end or split the store's
//! transaction, change the schema, attach a database, or set a pragma. Any of these would
//! let a change escape its packet or the check. SQLite's authorizer refuses such a
//! statement when it is prepared, so it never runs.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

use crate::error::Result;

/// Installed once on the write connection; on only while the caller's code runs.
pub(crate) struct Guard {
    on: Arc<AtomicBool>,
}

impl Guard {
    pub(crate) fn install(conn: &mut Connection) -> Result<Guard> {
        let on = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&on);
        conn.authorizer(Some(move |ctx: AuthContext<'_>| {
            if seen.load(Ordering::Relaxed) && refused(&ctx.action) { Authorization::Deny } else { Authorization::Allow }
        }))?;
        Ok(Guard { on })
    }

    /// Runs the caller's `f` with the guard on.
    pub(crate) fn around<T>(&self, f: impl FnOnce() -> T) -> T {
        struct Off<'a>(&'a AtomicBool);
        impl Drop for Off<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
            }
        }
        self.on.store(true, Ordering::Relaxed);
        let _off = Off(&self.on);
        f()
    }
}

const DESCRIBING: [&str; 6] = ["table_info", "table_xinfo", "index_list", "index_info", "index_xinfo", "foreign_key_list"];

fn refused(action: &AuthAction) -> bool {
    use AuthAction::*;
    match action {
        Transaction { .. } | Savepoint { .. } | Attach { .. } | Detach { .. } | AlterTable { .. } => true,
        CreateIndex { .. } | CreateTable { .. } | CreateTempIndex { .. } | CreateTempTable { .. } | CreateTempTrigger { .. } => true,
        CreateTempView { .. } | CreateTrigger { .. } | CreateView { .. } | CreateVtable { .. } => true,
        DropIndex { .. } | DropTable { .. } | DropTempIndex { .. } | DropTempTable { .. } | DropTempTrigger { .. } => true,
        DropTempView { .. } | DropTrigger { .. } | DropView { .. } | DropVtable { .. } => true,
        // A pragma with an argument sets something, unless it only describes a table (the
        // session extension itself asks `table_info`).
        Pragma { pragma_name, pragma_value } => pragma_value.is_some() && !DESCRIBING.contains(&pragma_name.to_ascii_lowercase().as_str()),
        _ => false,
    }
}
