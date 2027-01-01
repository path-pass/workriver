//! The SQLite backend (code.md 4.5): the store as a [`Backend`] for the owners' ports, so
//! that every commit reaches one hook.
//!
//! The store's connection is not `Sync`, so the store is behind a lock; reads run beside it
//! on read-only connections of their own. A unit is the write connection inside the store's
//! transaction; a view is a connection inside a transaction: a write's or a reader's. Writes
//! are serial, so a closure runs once.

use std::any::{Any, TypeId};
use std::cell::Cell;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use rusqlite::{Connection, Transaction, TransactionBehavior};
use workriver_unit::{Backend, Fault, FaultKind};

use super::error::{Error, Result};
use super::read::ReadHandle;
use super::database::Store;

type Listener = dyn Fn(&[&str], &Raised) + Send + Sync;

/// What a unit raised for after its commit ([`Unit::raise`]): values of any type, in the order
/// raised. The type is the kind: a listener takes the values raised as its own type
/// ([`Raised::of`]) and gets them as they were raised, with no text between. It promises no
/// row: what reads it afterwards finds the row or finds none.
#[derive(Default)]
pub struct Raised(
    Vec<(TypeId, Box<dyn Any + Send + Sync>)>,
    #[cfg(feature = "stand-in")] pub(crate) [u128; 3],
);

impl Raised {
    #[cfg(feature = "stand-in")]
    #[inline(never)]
    fn measure_main_write(&mut self, waiting: std::time::Instant, acquired: std::time::Instant, commit: u128) {
        let held = acquired.elapsed();
        self.1 = [(acquired - waiting).as_micros(), held.as_micros(), commit];
    }

    /// The values raised as `T`, in the order raised.
    pub fn of<T: Any>(&self) -> impl Iterator<Item = &T> {
        self.0.iter().filter(|(t, _)| *t == TypeId::of::<T>()).map(|(_, v)| v.downcast_ref::<T>().expect("a value raised as T is a T"))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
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

impl Drop for Callback {
    fn drop(&mut self) {
        IN_CALLBACK.set(self.0);
    }
}

/// The daemon's main database as a backend.
pub struct Sqlite {
    #[cfg(test)]
    pub(crate) writes: std::sync::atomic::AtomicUsize,
    /// The write connection and everything that writes through it.
    store: Mutex<Store>,
    pub(super) pause: Mutex<super::access::Pause>,
    read: ReadHandle,
    version: i64,
    #[cfg(feature = "stand-in")]
    writer_times: std::sync::OnceLock<()>,
    listeners: RwLock<Vec<Arc<Listener>>>,
}

/// One write of the SQLite backend: the write connection inside the store's transaction, and
/// a view of the same connection, so the unit reads its own writes.
pub struct Unit<'a> {
    view: View<'a>,
    /// What this unit raised, handed to the listeners after its commit; dropped with the unit
    /// when it rolls back or panics.
    raised: Raised,
}

impl<'a> Unit<'a> {
    /// The write connection, inside the store's transaction: the store's own, and the tests'
    /// under `stand-in`.
    #[cfg(not(feature = "stand-in"))]
    pub(super) fn conn(&self) -> &'a Connection {
        self.view.conn
    }

    #[cfg(feature = "stand-in")]
    pub fn conn(&self) -> &'a Connection {
        self.view.conn
    }

    /// Names `what` for the listeners of this unit's commit, in the order raised, as its own
    /// type. A unit that does not commit raises nothing.
    pub fn raise<T: Any + Send + Sync>(&mut self, what: T) {
        self.raised.0.push((TypeId::of::<T>(), Box::new(what)));
    }
}

/// One consistent read of the SQLite backend: a connection inside a transaction.
pub struct View<'a> {
    conn: &'a Connection,
}

impl<'a> View<'a> {
    /// The connection, inside the read's transaction: the store's own, and the tests' under
    /// `stand-in`.
    #[cfg(not(feature = "stand-in"))]
    pub(super) fn conn(&self) -> &'a Connection {
        self.conn
    }

    #[cfg(feature = "stand-in")]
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

    /// Runs `f` once, in one write transaction.
    fn write<T, E: From<Fault>>(&self, f: impl Fn(&mut Unit<'_>) -> Result<T, E>) -> Result<T, E> {
        self.transaction(true, f)
    }

    /// A reader of its own, in one read transaction: it runs beside the writes.
    fn read<T, E: From<Fault>>(&self, f: impl Fn(&View<'_>) -> Result<T, E>) -> Result<T, E> {
        Callback::check()?;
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
    pub(crate) fn close_writer(&self) {
        self.store().close();
    }

    /// Check work after taking the writer. Publish a proof or removal
    /// only on commit, before any other write can get in.
    pub(super) fn transaction<T, E: From<Fault>>(&self, work: bool, f: impl Fn(&mut Unit<'_>) -> Result<T, E>) -> Result<T, E> {
        Callback::check()?;
        let mut raised = Raised::default();
        let (out, tables) = {
            #[cfg(feature = "stand-in")]
            let waiting = self.writer_times.get().map(|_| std::time::Instant::now());
            let store = self.store();
            #[cfg(feature = "stand-in")]
            let mut timing = waiting.map(|start| (start, std::time::Instant::now(), 0));
            if work && let Some(why) = self.pause.lock().unwrap().older(None) {
                return Err(Fault::unavailable(why).into())
            }
            let done = match store.write(#[cfg(feature = "stand-in")] timing.as_mut().map(|t| &mut t.2), |conn| {
                let _callback = Callback::enter();
                #[cfg(test)]
                self.writes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut unit = Unit { view: View { conn }, raised: Raised::default() };
                let out = f(&mut unit).map_err(Carried::Caller)?;
                raised = unit.raised;
                Ok(out)
            }) {
                Ok(done) => done,
                Err(Carried::Store(e)) => return Err(Fault::from(e).into()),
                Err(Carried::Caller(e)) => return Err(e),
            };
            self.pause.lock().unwrap().committed(&raised);
            #[cfg(feature = "stand-in")]
            if let Some((start, acquired, commit)) = timing {
                raised.measure_main_write(start, acquired, commit);
            }
            done
        };
        self.tell(&tables, &raised);
        Ok(out)
    }

    /// The data service's main file. Its commits must survive a loss of power.
    pub(crate) fn open_main(data: &Path) -> Result<Sqlite> {
        Store::open(&data.join("workriver.sqlite"), &super::schema(), true).map(Self::from_store)
    }

    /// The seed and the tests' own fixtures need no full disk flush.
    #[cfg(feature = "stand-in")]
    pub fn open(path: &Path, schema: &super::Schema) -> Result<Sqlite> {
        Store::open(path, schema, false).map(Self::from_store)
    }

    fn from_store(store: Store) -> Sqlite {
        let (read, version) = (store.read_handle(), store.schema_version());
        Sqlite {
            #[cfg(test)]
            writes: Default::default(),
            #[cfg(feature = "stand-in")]
            writer_times: Default::default(),
            pause: Default::default(), store: Mutex::new(store), read, version, listeners: RwLock::new(Vec::new()),
        }
    }

    /// Calls `f` after each commit, outside the lock and on the committing thread, with the
    /// names of the tables whose rows it changed and what its unit raised, in that order. A
    /// listener only passes the notice on.
    pub fn on_commit(&self, f: impl Fn(&[&str], &Raised) + Send + Sync + 'static) {
        self.listeners.write().unwrap_or_else(PoisonError::into_inner).push(Arc::new(f));
    }

    #[cfg(feature = "stand-in")]
    pub(crate) fn measure_writes(&self) {
        super::database::assert_flush_settings(self.store().measured_connection(), cfg!(target_os = "macos"));
        self.writer_times.set(()).unwrap();
    }

    pub fn schema_version(&self) -> i64 {
        self.version
    }

    pub fn read_handle(&self) -> ReadHandle {
        self.read.clone()
    }

    /// The store. A panic inside a write rolled its transaction back and turned the guard
    /// off, so a lock it poisoned guards a consistent store.
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Calls every listener with `tables` and `raised`, unless nothing changed and nothing was
    /// raised. The listeners are taken out first, so one may register another.
    fn tell(&self, tables: &[String], raised: &Raised) {
        if tables.is_empty() && raised.is_empty() {
            return;
        }
        let listeners: Vec<Arc<Listener>> = self.listeners.read().unwrap_or_else(PoisonError::into_inner).clone();
        let tables: Vec<&str> = tables.iter().map(String::as_str).collect();
        for listener in listeners {
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| listener(&tables, raised))) {
                let _ = writeln!(std::io::stderr().lock(), "the store: a post-commit listener panicked");
                // A listener can panic with its own type. Its destructor is listener code too.
                if let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
                    std::mem::forget(second);
                }
            }
        }
    }
}
