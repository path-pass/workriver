//! The SQLite backend (code.md 4.5): the store as a [`Backend`] for the owners' ports, and
//! the stream API that `sync` uses through it, so that every commit reaches one hook.
//!
//! The store's connection is not `Sync`, so the store is behind a lock; reads run beside it
//! on read-only connections of their own. A unit is a [`WriteTx`] with the side it was
//! opened for; a view is a connection inside a transaction: a write's, a reader's or an
//! apply's. Writes are serial, so a closure runs once.

use std::cell::Cell;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use rusqlite::{Connection, Transaction, TransactionBehavior};
use workriver_unit::{Backend, Fault, FaultKind, MachineId, Side};

use crate::apply::Applied;
use crate::error::{Error, Result};
use crate::local::{Commit, Packet};
use crate::read::ReadHandle;
use crate::registry::Schema;
use crate::store::Store;
use crate::stream::Stream;
use crate::whole::{Replace, Whole};
use crate::write::WriteTx;

type Listener = dyn Fn(&[&str]) + Send + Sync;

type Before = dyn Fn() + Send + Sync;

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
    /// The thread runs the hook of [`Sqlite::before_unit`]: its own units call it no more.
    static IN_BEFORE: Cell<bool> = const { Cell::new(false) };
}

struct Callback(bool);

impl Callback {
    fn enter() -> Self {
        Self(IN_CALLBACK.replace(true))
    }

    fn check() -> Result<(), Fault> {
        if IN_CALLBACK.get() {
            return Err(Fault::new(FaultKind::Refused, "use the unit or view supplied to this callback"));
        }
        Ok(())
    }
}

/// Ends [`Sqlite::before_unit`]'s hook on its thread, also when it panics.
struct Reset;

impl Drop for Reset {
    fn drop(&mut self) {
        IN_BEFORE.set(false);
    }
}

impl Drop for Callback {
    fn drop(&mut self) {
        IN_CALLBACK.set(self.0);
    }
}

/// One machine's main database as a backend.
pub struct Sqlite {
    /// The write connection and everything that writes through it.
    store: Mutex<Store>,
    read: ReadHandle,
    me: Stream,
    version: i64,
    /// The local tables this store registers as derived (emptied by every whole-content
    /// apply).
    derived: Arc<[&'static str]>,
    listeners: RwLock<Vec<Arc<Listener>>>,
    before: RwLock<Option<Arc<Before>>>,
}

/// One write of the SQLite backend: the store's write transaction, the side it was opened
/// for, and a view of the same connection, so the unit reads its own writes.
pub struct Unit<'a> {
    tx: &'a WriteTx<'a>,
    side: &'a Side,
    view: View<'a>,
}

impl<'a> Unit<'a> {
    pub fn tx(&self) -> &WriteTx<'a> {
        self.tx
    }

    /// The write connection, inside the store's transaction, under the store's guard.
    pub fn conn(&self) -> &'a Connection {
        self.view.conn
    }

    /// The owner every row this unit writes must carry.
    pub fn owner(&self) -> &str {
        self.tx.owner()
    }

    pub fn side(&self) -> &Side {
        self.side
    }
}

/// One consistent read of the SQLite backend: a connection inside a transaction.
pub struct View<'a> {
    conn: &'a Connection,
}

impl<'a> View<'a> {
    pub fn conn(&self) -> &'a Connection {
        self.conn
    }
}

/// The closure's error, carried through the store's `From<Error>` bound.
enum Carried<E> {
    Store(Error),
    Caller(E),
}

impl<E> From<Error> for Carried<E> {
    fn from(e: Error) -> Carried<E> {
        Carried::Store(e)
    }
}

impl Backend for Sqlite {
    type Unit<'a> = Unit<'a>;
    type View<'a> = View<'a>;

    /// `Side::Project` writes the project stream, `Side::Machine` that machine's stream,
    /// which must be this machine's. Runs `f` once.
    fn write<T, E: From<Fault>>(&self, side: &Side, f: impl Fn(&mut Unit<'_>) -> Result<T, E>) -> Result<T, E> {
        Callback::check()?;
        self.before();
        let stream = match side {
            Side::Project => Stream::PROJECT,
            Side::Machine(id) => Stream::machine(id),
        };
        let (out, tables) = {
            let store = self.store();
            match store.write(&stream, |tx| {
                let _callback = Callback::enter();
                f(&mut Unit { tx, side, view: View { conn: tx.conn() } }).map_err(Carried::Caller)
            }) {
                Ok((out, commit)) => (out, changed(&store, commit)),
                Err(Carried::Store(e)) => return Err(Fault::from(e).into()),
                Err(Carried::Caller(e)) => return Err(e),
            }
        };
        self.tell(&tables);
        Ok(out)
    }

    /// A reader of its own, in one read transaction: it runs beside the writes.
    fn read<T, E: From<Fault>>(&self, f: impl Fn(&View<'_>) -> Result<T, E>) -> Result<T, E> {
        Callback::check()?;
        self.before();
        let fault = |e: Error| E::from(Fault::from(e));
        let conn = self.read.reader().map_err(fault)?;
        let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Deferred).map_err(|e| fault(e.into()))?;
        let out = {
            let _callback = Callback::enter();
            f(&View { conn: &conn })?
        };
        tx.commit().map_err(|e| fault(e.into()))?;
        Ok(out)
    }

    fn view<'u>(unit: &'u Unit<'_>) -> &'u View<'u> {
        &unit.view
    }
}

impl Sqlite {
    /// [`Store::open`], as a backend.
    pub fn open(path: &Path, machine: &MachineId, schema: &Schema) -> Result<Sqlite> {
        let store = Store::open(path, machine, schema)?;
        let (read, me, version, derived) = (store.read_handle(), store.machine().clone(), store.schema_version(), Arc::clone(&store.derived));
        Ok(Sqlite { store: Mutex::new(store), read, me, version, derived, listeners: RwLock::new(Vec::new()), before: RwLock::new(None) })
    }

    /// Whether `table` is registered as derived in this store: an adapter that keeps derived
    /// rows asks before it relies on their being emptied.
    pub fn is_derived(&self, table: &str) -> bool {
        self.derived.iter().any(|d| d.eq_ignore_ascii_case(table))
    }

    /// Calls `f` after each commit, outside the lock and on the committing thread, with the
    /// tables it changed: the synced ones of its packet, and the local ones a write wrote
    /// (also when it made no packet). A listener only passes the notice on.
    pub fn on_commit(&self, f: impl Fn(&[&str]) + Send + Sync + 'static) {
        self.listeners.write().unwrap_or_else(PoisonError::into_inner).push(Arc::new(f));
    }

    /// Calls `f` as each unit, read or write, is about to begin: on the calling thread,
    /// outside the store's lock and outside any unit, so `f` may commit units of its own (its
    /// units do not call it again). The boundary between two units is where another writer
    /// may commit; a test puts its writes there. Replaces the one set before.
    pub fn before_unit(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.before.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(f));
    }

    fn before(&self) {
        if IN_BEFORE.get() {
            return;
        }
        let Some(f) = self.before.read().unwrap_or_else(PoisonError::into_inner).clone() else { return };
        IN_BEFORE.set(true);
        let _reset = Reset;
        f();
    }

    /// This machine's own stream.
    pub fn machine(&self) -> &Stream {
        &self.me
    }

    pub fn schema_version(&self) -> i64 {
        self.version
    }

    pub fn read_handle(&self) -> ReadHandle {
        self.read.clone()
    }

    /// [`Store::rebase_own_project`].
    pub fn rebase_own_project(&self) -> Result<()> {
        self.store().rebase_own_project()
    }

    /// [`Store::trim`].
    pub fn trim(&self, stream: &Stream, peers: &[i64], keep: u32) -> Result<usize> {
        self.store().trim(stream, peers, keep)
    }

    /// [`Store::apply`]; what it changed reaches the hook.
    pub fn apply(&self, p: &Packet) -> Result<Applied> {
        let applied = self.store().apply(p)?;
        self.tell_applied(&applied);
        Ok(applied)
    }

    /// [`Store::apply_verified`], the verification given a view of the apply's transaction.
    pub fn apply_verified<E: From<Error>>(&self, p: &Packet, verify: impl FnOnce(&View<'_>) -> Result<(), E>) -> Result<Applied, E> {
        let applied = self.store().apply_verified(p, |conn| {
            let _callback = Callback::enter();
            verify(&View { conn })
        })?;
        self.tell_applied(&applied);
        Ok(applied)
    }

    /// [`Store::apply_whole`]; what it changed reaches the hook.
    pub fn apply_whole(&self, w: &Whole, replace: Replace) -> Result<Commit> {
        let commit = self.store().apply_whole(w, replace)?;
        self.tell(&names(Some(&commit)));
        Ok(commit)
    }

    /// [`Store::apply_whole_verified`], the verification given a view of its transaction.
    pub fn apply_whole_verified<E: From<Error>>(&self, w: &Whole, replace: Replace, verify: impl FnOnce(&View<'_>) -> Result<(), E>) -> Result<Commit, E> {
        let commit = self.store().apply_whole_verified(w, replace, |conn| {
            let _callback = Callback::enter();
            verify(&View { conn })
        })?;
        self.tell(&names(Some(&commit)));
        Ok(commit)
    }

    /// The store. A panic inside a write rolled its transaction back and turned the guard
    /// off, so a lock it poisoned guards a consistent store.
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell_applied(&self, applied: &Applied) {
        if let Applied::Applied(commit) = applied {
            self.tell(&names(Some(commit)));
        }
    }

    /// Calls every listener with `tables`, unless nothing changed. The listeners are taken
    /// out first, so one may register another.
    fn tell(&self, tables: &[String]) {
        if tables.is_empty() {
            return;
        }
        let listeners: Vec<Arc<Listener>> = self.listeners.read().unwrap_or_else(PoisonError::into_inner).clone();
        let tables: Vec<&str> = tables.iter().map(String::as_str).collect();
        for listener in listeners {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| listener(&tables))) {
                let _ = writeln!(std::io::stderr().lock(), "workriver-store: a post-commit listener panicked");
                // A listener can panic with its own type. Its destructor is listener code too.
                if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                    std::mem::forget(second);
                }
            }
        }
    }
}

fn names(commit: Option<&Commit>) -> Vec<String> {
    commit.map_or_else(Vec::new, |c| c.tables.iter().map(|t| t.to_string()).collect())
}

/// What a write changed: the synced tables of its packet, then the local tables its
/// statements wrote. The store's own tables are never written by a write's statements.
fn changed(store: &Store, commit: Option<Commit>) -> Vec<String> {
    let mut tables = names(commit.as_ref());
    let synced = |t: &str| store.tables.iter().any(|s| s.name.eq_ignore_ascii_case(t));
    tables.extend(store.guard.written().into_iter().filter(|t| !synced(t)));
    tables
}
