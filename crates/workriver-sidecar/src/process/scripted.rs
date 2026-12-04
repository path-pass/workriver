//! A process table a test scripts (sidecar.md 14.1.2: "a table that holds a worker at a
//! named point, refuses one send, cannot be listed, or gives another boot"), whose sends it
//! can read. What to signal is always the product's choice; this only answers its reads and
//! records its sends.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use super::table::{Env, FileId, Hold, Holds, NoHold, Row, Table};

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
    /// Pids whose row cannot be read (an error, not "no such process").
    unreadable_rows: HashSet<u32>,
    failing_envs: HashSet<u32>,
    /// How many more reads of each one's environment the system cannot show (macOS's
    /// `EINVAL` for a listed process, an exec or an exit).
    unavailable_envs: HashMap<u32, usize>,
    /// Processes whose environment one read gives under several readings (macOS's record).
    readings: HashMap<u32, Vec<HashMap<String, String>>>,
    sends: Vec<(u32, libc::c_int)>,
    /// Called with the target after its hold is taken and before it is read again.
    after_hold: Option<Hook>,
    /// Every call, in order: `boot`, `list`, `row <pid>`, `env <pid>`, `hold <pid>`,
    /// `signal <pid>`, `child <pid>`, and what a test notes itself ([`Scripted::note`]).
    trace: Vec<String>,
    /// Changes made to the table right after a named call returned its answer, once.
    at: Vec<(String, Hook)>,
    /// How long each call takes, and when each in the trace ended.
    slow: std::time::Duration,
    times: Vec<std::time::Instant>,
}

/// Puts a call into the trace, after its answer was taken, and makes the changes named for it
/// (the first waiting for that call, which is then spent).
fn mark(i: &mut Inner, what: String) {
    std::thread::sleep(i.slow);
    i.times.push(std::time::Instant::now());
    if let Some(n) = i.at.iter().position(|(k, _)| *k == what) {
        let (_, mut h) = i.at.remove(n);
        h(&mut i.procs, 0);
    }
    i.trace.push(what);
}

/// The scripted table. Clones share it.
#[derive(Clone)]
pub struct Scripted {
    inner: Arc<Mutex<Inner>>,
}

impl Scripted {
    pub fn new(boot: &str) -> Scripted {
        let inner = Inner { procs: BTreeMap::new(), boot: Ok(boot.into()), unlisted: false, no_descriptor: false, refused: HashSet::new(), unreadable_rows: HashSet::new(), failing_envs: HashSet::new(), unavailable_envs: HashMap::new(), readings: HashMap::new(), sends: Vec::new(), after_hold: None, trace: Vec::new(), at: Vec::new(), slow: std::time::Duration::ZERO, times: Vec::new() };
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

    /// The row of `pid` cannot be read from now on: an error, never an answer.
    pub fn unreadable_row(&self, pid: u32) {
        self.with(|i| i.unreadable_rows.insert(pid));
    }

    /// The next `reads` reads of `pid`'s environment are "could not be shown now"
    /// ([`Env::Unavailable`]); `usize::MAX`, every one.
    /// The environment of `pid` read under each of `readings` at once, as a record that does
    /// not say where its arguments end gives it ([`Env::Readings`]).
    pub fn readings(&self, pid: u32, readings: &[&[(&str, &str)]]) {
        let r = readings.iter().map(|vars| vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()).collect();
        self.with(|i| i.readings.insert(pid, r));
    }

    pub fn unavailable_env(&self, pid: u32, reads: usize) {
        self.with(|i| i.unavailable_envs.insert(pid, reads));
    }

    /// Reads of `pid`'s environment fail (an error that is no refusal: A4).
    pub fn failing_env(&self, pid: u32) {
        self.with(|i| i.failing_envs.insert(pid));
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

    /// Every call so far, in order.
    pub fn trace(&self) -> Vec<String> {
        self.with(|i| i.trace.clone())
    }

    /// Forgets the calls so far.
    pub fn clear_trace(&self) {
        self.with(|i| i.trace.clear());
    }

    /// Changes the table right after the next call `call` (as the trace names it) returned.
    /// Each call takes `d` from now on.
    pub fn slow(&self, d: std::time::Duration) {
        self.with(|i| i.slow = d);
    }

    /// The calls that ended after `t`.
    pub fn calls_after(&self, t: std::time::Instant) -> Vec<String> {
        self.with(|i| i.trace.iter().zip(&i.times).filter(|(_, at)| **at > t).map(|(w, _)| w.clone()).collect())
    }

    pub fn at(&self, call: &str, hook: Hook) {
        self.with(|i| i.at.push((call.to_string(), hook)));
    }

    /// Puts what a test did into the trace (a read of the daemon's identity, say).
    pub fn note(&self, what: &str) {
        self.with(|i| mark(i, what.to_string()));
    }
}

impl Table for Scripted {
    fn boot(&self) -> io::Result<String> {
        self.with(|i| {
            let r = i.boot.clone().map_err(io::Error::other);
            mark(i, "boot".into());
            r
        })
    }

    fn list(&self, by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
        self.with(|i| {
            let r = if by.is_some_and(|b| std::time::Instant::now() >= b) {
                Err(io::Error::other(super::table::LATE))
            } else if i.unlisted { Err(io::Error::other("the table cannot be listed")) } else { Ok(i.procs.values().filter(|p| p.row.mine).map(|p| p.row.clone()).collect()) };
            mark(i, "list".into());
            r
        })
    }

    fn row(&self, pid: u32) -> io::Result<Option<Row>> {
        self.with(|i| {
            let r = if i.unreadable_rows.contains(&pid) { Err(io::Error::other(format!("the row of {pid} cannot be read"))) } else { Ok(i.procs.get(&pid).map(|p| p.row.clone())) };
            mark(i, format!("row {pid}"));
            r
        })
    }

    fn env(&self, pid: u32, names: &[&str]) -> Env {
        self.with(|i| {
            let r = match i.procs.get(&pid) {
                Some(_) if i.failing_envs.contains(&pid) => Env::Failed(format!("the environment of {pid} cannot be read")),
                Some(p) if !p.row.exited && i.unavailable_envs.get(&pid).is_some_and(|n| *n > 0) => {
                    let n = i.unavailable_envs.get_mut(&pid).expect("asked just now");
                    *n = n.saturating_sub(usize::from(*n != usize::MAX));
                    Env::Unavailable(format!("the environment of {pid} could not be shown now"))
                }
                None => Env::Gone,
                Some(p) if p.row.exited => Env::Gone,
                Some(_) if i.readings.contains_key(&pid) => {
                    let mut r: Vec<Vec<Option<String>>> = i.readings[&pid].iter().map(|e| names.iter().map(|n| e.get(*n).cloned()).collect()).collect();
                    r.dedup();
                    if r.len() == 1 { Env::Values(r.remove(0)) } else { Env::Readings(r) }
                }
                Some(p) => match &p.env {
                    None => Env::Unreadable,
                    Some(e) if e.is_empty() => Env::Unreadable,
                    Some(e) => Env::Values(names.iter().map(|n| e.get(*n).cloned()).collect()),
                },
            };
            mark(i, format!("env {pid}"));
            r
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
            mark(i, format!("hold {pid}"));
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
        self.with(|i| mark(i, format!("signal {}", hold.pid)));
        self.deliver(hold.pid, sig)
    }

    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
        self.with(|i| mark(i, format!("child {pid}")));
        self.deliver(pid, sig)
    }
}

impl Scripted {
    fn deliver(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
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
