//! A process table a test scripts (sidecar.md 14.1.2: "a table that holds a worker at a
//! named point, refuses one send, cannot be listed, or gives another boot"), whose sends it
//! can read. What to signal is always the product's choice; this only answers its reads and
//! records its sends.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use super::table::{FileId, Hold, Holds, NoHold, Row, Table, Var};

/// One scripted process.
#[derive(Clone, Debug)]
pub struct Proc {
    pub row: Row,
    /// Its environment; none: it cannot be read.
    pub env: Option<BTreeMap<String, String>>,
    /// The files it holds a descriptor of.
    pub files: Vec<FileId>,
    /// The signal that ends it (KILL ends every one); none: it survives every signal.
    pub dies_at: Option<libc::c_int>,
}

/// A change made to the table at a step of the product's.
pub type Hook = Box<dyn FnMut(&mut BTreeMap<u32, Proc>, u32) + Send>;

struct Inner {
    procs: BTreeMap<u32, Proc>,
    boot: Result<String, String>,
    unlisted: bool,
    no_descriptor: bool,
    refused: HashSet<u32>,
    sends: Vec<(u32, libc::c_int)>,
    /// Called with the target after its hold is taken and before it is read again.
    after_hold: Option<Hook>,
}

/// The scripted table. Clones share it.
#[derive(Clone)]
pub struct Scripted {
    inner: Arc<Mutex<Inner>>,
}

impl Scripted {
    pub fn new(boot: &str) -> Scripted {
        let inner = Inner { procs: BTreeMap::new(), boot: Ok(boot.into()), unlisted: false, no_descriptor: false, refused: HashSet::new(), sends: Vec::new(), after_hold: None };
        Scripted { inner: Arc::new(Mutex::new(inner)) }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.inner.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// A process of this account that TERM ends, with `env` (none: unreadable).
    pub fn add(&self, pid: u32, parent: u32, group: u32, session: u32, start: u64, env: Option<&[(&str, &str)]>) {
        let env = env.map(|e| e.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        let row = Row { pid, start, parent, group, session, exited: false, mine: true };
        self.with(|i| i.procs.insert(pid, Proc { row, env, files: Vec::new(), dies_at: Some(libc::SIGTERM) }));
    }

    /// Changes one process.
    pub fn edit(&self, pid: u32, f: impl FnOnce(&mut Proc)) {
        self.with(|i| {
            if let Some(p) = i.procs.get_mut(&pid) {
                f(p);
            }
        });
    }

    pub fn remove(&self, pid: u32) {
        self.with(|i| i.procs.remove(&pid));
    }

    pub fn alive(&self, pid: u32) -> bool {
        self.with(|i| i.procs.get(&pid).is_some_and(|p| !p.row.exited))
    }

    /// Every send, in order: (pid, signal).
    pub fn sends(&self) -> Vec<(u32, libc::c_int)> {
        self.with(|i| i.sends.clone())
    }

    /// The sends to `pid`.
    pub fn sends_to(&self, pid: u32) -> Vec<libc::c_int> {
        self.sends().into_iter().filter(|(p, _)| *p == pid).map(|(_, s)| s).collect()
    }

    pub fn refuse(&self, pid: u32) {
        self.with(|i| i.refused.insert(pid));
    }

    pub fn unlist(&self, unlisted: bool) {
        self.with(|i| i.unlisted = unlisted);
    }

    pub fn boot_is(&self, boot: Result<&str, &str>) {
        self.with(|i| i.boot = boot.map(str::to_owned).map_err(str::to_owned));
    }

    pub fn no_descriptor(&self, none: bool) {
        self.with(|i| i.no_descriptor = none);
    }

    pub fn after_hold(&self, hook: Hook) {
        self.with(|i| i.after_hold = Some(hook));
    }
}

impl Table for Scripted {
    fn boot(&self) -> io::Result<String> {
        self.with(|i| i.boot.clone().map_err(io::Error::other))
    }

    fn list(&self) -> io::Result<Vec<Row>> {
        self.with(|i| if i.unlisted { Err(io::Error::other("the table cannot be listed")) } else { Ok(i.procs.values().filter(|p| p.row.mine).map(|p| p.row.clone()).collect()) })
    }

    fn row(&self, pid: u32) -> io::Result<Option<Row>> {
        Ok(self.with(|i| i.procs.get(&pid).map(|p| p.row.clone())))
    }

    fn var(&self, pid: u32, name: &str) -> Var {
        self.with(|i| match i.procs.get(&pid) {
            None => Var::Gone,
            Some(p) if p.row.exited => Var::Gone,
            Some(p) => match &p.env {
                None => Var::Unreadable,
                Some(e) if e.is_empty() => Var::Unreadable,
                Some(e) => e.get(name).map_or(Var::Absent, |v| Var::Value(v.clone())),
            },
        })
    }

    fn holds(&self, pid: u32, file: FileId) -> io::Result<Holds> {
        Ok(self.with(|i| match i.procs.get(&pid) {
            None => Holds::Gone,
            Some(p) if p.files.contains(&file) => Holds::Yes,
            Some(_) => Holds::No,
        }))
    }

    fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
        let mut hook = self.with(|i| {
            if i.no_descriptor {
                return Err(NoHold::NoDescriptor);
            }
            if !i.procs.contains_key(&pid) {
                return Err(NoHold::Gone);
            }
            Ok(i.after_hold.take())
        })?;
        if let Some(h) = hook.as_mut() {
            self.with(|i| h(&mut i.procs, pid));
            self.with(|i| i.after_hold = hook);
        }
        Ok(Hold {
            pid,
            #[cfg(target_os = "linux")]
            fd: None,
        })
    }

    fn signal(&self, hold: &Hold, sig: libc::c_int) -> io::Result<bool> {
        self.signal_child(hold.pid, sig)
    }

    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
        self.with(|i| {
            i.sends.push((pid, sig));
            if i.refused.contains(&pid) {
                return Err(io::Error::from_raw_os_error(libc::EPERM));
            }
            let Some(p) = i.procs.get(&pid) else { return Ok(false) };
            if p.dies_at.is_some_and(|d| d == sig || sig == libc::SIGKILL) {
                i.procs.remove(&pid);
                for q in i.procs.values_mut().filter(|q| q.row.parent == pid) {
                    q.row.parent = 1;
                }
            }
            Ok(true)
        })
    }
}
