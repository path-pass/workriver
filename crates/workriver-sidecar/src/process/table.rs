//! The process table, as rule A reads it (sidecar.md 6.0): the boot, every process of this
//! account, the variables of one process from one complete read of its environment or why
//! there is none, whether a process holds a descriptor of a file, and the hold and the signal
//! a send goes through. Behind one trait, [`Table`]: [`System`] is the machine's, [`Until`]
//! the same under a close's deadline; under `testing` a test scripts one
//! ([`super::scripted::Scripted`]) and reads its sends.
//!
//! Carried from the present system's `common/process.rs` by copy (the environment's parse;
//! that file keeps its own until the cutover), without its send by number.

use std::io;

use serde::{Deserialize, Serialize};

/// A process's identity in a form that survives reuse (6.0, A3): its pid, its start (in the
/// unit of [`super::start`], 4.3) and the boot it was read under. An identity under another
/// boot names nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Identity {
    pub pid: u32,
    pub start: u64,
    pub boot: String,
}

/// One process as one read gives it: pid, start, parent, group and session, from one call
/// of the system's (Linux: one read of `/proc/<pid>/stat`; macOS: the process's record, and
/// its session by `getsid`, between two reads of the record that give the same start).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub pid: u32,
    pub start: u64,
    pub parent: u32,
    pub group: u32,
    pub session: u32,
    /// It has exited and is not reaped yet: nothing of it runs.
    pub exited: bool,
    /// It is this account's.
    pub mine: bool,
    /// Its command's name as the system keeps it with the process (macOS `p_comm`, Linux
    /// `comm`), from the same read; empty for another account's.
    pub name: String,
}

impl Row {
    /// A process of another account as a row says it: its pid, parent and start, and nothing
    /// else of it (6.0, A2): no group, no session, no state.
    pub fn foreign(pid: u32, parent: u32, start: u64) -> Row {
        Row { pid, start, parent, group: 0, session: 0, exited: false, mine: false, name: String::new() }
    }
}

/// One process as the whole table's one read gives it (sidecar.md 6.1.1: macOS
/// `KERN_PROC_ALL`): its pid, parent and start and whether it is this account's; of this
/// account's, its group and whether it has exited. **No session**: the system's record has
/// none to give, so a session is only ever read with the process's row ([`Table::row`]), and
/// what this says can never be taken for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    pub pid: u32,
    pub start: u64,
    pub parent: u32,
    /// Its group; 0 for another account's.
    pub group: u32,
    /// It has exited and is not reaped yet; false for another account's.
    pub exited: bool,
    pub mine: bool,
}

impl From<&Row> for Brief {
    fn from(r: &Row) -> Brief {
        Brief { pid: r.pid, start: r.start, parent: r.parent, group: r.group, exited: r.exited, mine: r.mine }
    }
}

/// What a parent chain is walked by (6.0, A2): a process's pid, its parent and its start, as
/// one listing gives them.
pub trait Linked {
    fn pid(&self) -> u32;
    fn parent(&self) -> u32;
    fn start(&self) -> u64;
}

impl Linked for Row {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn parent(&self) -> u32 {
        self.parent
    }
    fn start(&self) -> u64 {
        self.start
    }
}

impl Linked for Brief {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn parent(&self) -> u32 {
        self.parent
    }
    fn start(&self) -> u64 {
        self.start
    }
}

/// One named variable of one process (6.0, A4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Var {
    /// Its value, from a complete read.
    Value(String),
    /// A complete read has no such variable.
    Absent,
    /// No complete, unambiguous read: withheld (macOS, a restricted binary such as the
    /// system's own), refused (Linux, a process that is not dumpable, or one ending), empty,
    /// cut, read more than one way, a name asked for shown twice with two values or not as
    /// text, or not shown now (an exec). Nothing is known of it.
    Unreadable,
    /// The process is gone.
    Gone,
    /// The read failed.
    Failed(String),
}

/// Several named variables of one process, from **one read of its environment** (6.0, A4):
/// the value of each, none where the complete read has no such variable; or why there are
/// none. **Only [`Env::Values`] admits a process** (R2): everything else admits nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Env {
    /// One complete, unambiguous read: the environment's end is in what was read.
    Values(Vec<Option<String>>),
    /// No complete, unambiguous read ([`Var::Unreadable`]).
    Unreadable,
    Gone,
    Failed(String),
}

impl Env {
    /// The answer for the `i`-th name asked.
    pub fn var(&self, i: usize) -> Var {
        match self {
            Env::Values(v) => v.get(i).cloned().flatten().map_or(Var::Absent, Var::Value),
            Env::Unreadable => Var::Unreadable,
            Env::Gone => Var::Gone,
            Env::Failed(e) => Var::Failed(e.clone()),
        }
    }
}

/// A file as the kernel names it: its device and its inode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub dev: u64,
    pub ino: u64,
}

impl FileId {
    /// The file a descriptor is open on.
    pub fn of(file: &std::fs::File) -> io::Result<FileId> {
        use std::os::unix::fs::MetadataExt;
        let m = file.metadata()?;
        Ok(FileId { dev: m.dev(), ino: m.ino() })
    }

    /// The file at `path`, its link followed.
    pub fn at(path: &std::path::Path) -> io::Result<FileId> {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(path)?;
        Ok(FileId { dev: m.dev(), ino: m.ino() })
    }
}

/// What a process holds of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Yes,
    No,
    Gone,
}

/// What lets a signal reach one process and no other: on Linux its pid descriptor, taken
/// before the identity is read again and used for the signal; on macOS only the number, the
/// read and the signal two adjacent calls (6.0, A3's stated limit).
#[derive(Debug)]
pub struct Hold {
    pub pid: u32,
    #[cfg(target_os = "linux")]
    pub(crate) fd: Option<std::os::fd::OwnedFd>,
}

/// Why no hold could be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoHold {
    /// The process is gone.
    Gone,
    /// The system gives no pid descriptor: nothing may be sent (Linux, A3).
    NoDescriptor,
    /// Another failure.
    Failed(String),
}

/// The process table. Every read may fail, and a failed read is never an answer (A4).
pub trait Table: Send + Sync {
    /// This run of the machine's name (A3): Linux `/proc/sys/kernel/random/boot_id`, macOS
    /// `kern.bootsessionuuid`. Never the boot time.
    fn boot(&self) -> io::Result<String>;
    /// Every process of this account, and of every other account the system shows (6.0, A2):
    /// the rows a parent chain is walked by. Of another account's process the row says its
    /// pid, parent and start alone (`mine` false), and nothing else of it is ever read; it is
    /// never a candidate. A row of another account the system does not show is left out (a
    /// hole in the chain: unknown). An error once `by` has passed, before the next row of this
    /// account is read.
    fn list(&self, by: Option<std::time::Instant>) -> io::Result<Vec<Row>>;
    /// The listing a scan reads (6.1.1), with **one attempt at the whole table**: where the
    /// system gives it in one read (macOS `KERN_PROC_ALL`), every process it shows as [`Brief`]
    /// says, nothing read of it one by one; where it has no such read (Linux) or refuses it (a
    /// macOS sandbox), the rows as [`Table::list`] reads them, the whole table not asked again.
    /// An error is the listing's, never an answer; none is begun once `by` has passed.
    fn listing(&self, by: Option<std::time::Instant>) -> io::Result<Listed> {
        Ok(Listed::Rows(self.list(by)?))
    }
    /// One process, read again; none when no process has that pid.
    fn row(&self, pid: u32) -> io::Result<Option<Row>>;
    /// The variables `names` of one process, from one read of its environment: values only
    /// when that read is complete and unambiguous.
    fn env(&self, pid: u32, names: &[&str]) -> Env;
    /// One variable of one process's environment, and nothing else of it.
    fn var(&self, pid: u32, name: &str) -> Var {
        self.env(pid, &[name]).var(0)
    }
    /// Whether `pid` holds a descriptor of `file`; an error when its descriptors cannot be
    /// listed (no answer).
    fn holds(&self, pid: u32, file: FileId) -> io::Result<Holds>;
    /// The hold a signal to `pid` goes through, taken before its identity is read again.
    fn hold(&self, pid: u32) -> Result<Hold, NoHold>;
    /// One signal through a hold. `Ok(false)`: the process was gone.
    fn signal(&self, hold: &Hold, sig: libc::c_int) -> io::Result<bool>;
    /// One signal to a child this process holds unreaped: its pid names nothing else.
    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool>;
}

/// One listing of a scan ([`Table::listing`]).
#[derive(Clone, Debug)]
pub enum Listed {
    /// The whole table from one read.
    Whole(Vec<Brief>),
    /// Each process's row, read one by one.
    Rows(Vec<Row>),
}

/// Said of what the close's time ran out on, before it was read or checked.
pub(crate) const LATE: &str = "the close's time ran out before it was checked";

/// The machine's own table.
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

/// The machine's table under a close's deadline (6.1 step 5: the deadline bounds the reads):
/// a read asks it before its first system call and between the calls it is made of (an
/// environment's, before the row read when it was not shown), and so does a hold; past it,
/// an error ([`LATE`]), never an answer.
#[derive(Clone, Copy, Debug)]
pub struct Until(pub std::time::Instant);

/// Whether the deadline `by` has passed: an error to give in place of the next call.
fn past(by: Option<std::time::Instant>) -> io::Result<()> {
    if by.is_some_and(|b| std::time::Instant::now() >= b) { Err(io::Error::other(LATE)) } else { Ok(()) }
}

/// This process's effective user, as the system's records name a process's account.
fn me() -> u32 {
    // SAFETY: no arguments, no failure mode.
    unsafe { libc::geteuid() }
}

/// The result of `kill` or `pidfd_send_signal`: `Ok(false)` for a process that is gone.
fn sent(r: libc::c_long) -> io::Result<bool> {
    if r == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ESRCH) { Ok(false) } else { Err(e) }
}

impl Table for System {
    fn boot(&self) -> io::Result<String> {
        boot()
    }

    fn list(&self, by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
        list(by)
    }

    fn listing(&self, by: Option<std::time::Instant>) -> io::Result<Listed> {
        listing(by)
    }

    fn row(&self, pid: u32) -> io::Result<Option<Row>> {
        row(pid, None)
    }

    fn env(&self, pid: u32, names: &[&str]) -> Env {
        env(pid, names, None)
    }

    fn holds(&self, pid: u32, file: FileId) -> io::Result<Holds> {
        holds(pid, file)
    }

    fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
        hold(pid)
    }

    fn signal(&self, hold: &Hold, sig: libc::c_int) -> io::Result<bool> {
        signal(hold, sig)
    }

    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
        signal_child(pid, sig)
    }
}

impl Table for Until {
    fn boot(&self) -> io::Result<String> {
        boot()
    }

    fn list(&self, by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
        list(Some(by.map_or(self.0, |b| b.min(self.0))))
    }

    fn listing(&self, by: Option<std::time::Instant>) -> io::Result<Listed> {
        listing(Some(by.map_or(self.0, |b| b.min(self.0))))
    }

    fn row(&self, pid: u32) -> io::Result<Option<Row>> {
        past(Some(self.0))?;
        row(pid, Some(self.0))
    }

    fn env(&self, pid: u32, names: &[&str]) -> Env {
        if let Err(e) = past(Some(self.0)) {
            return Env::Failed(e.to_string());
        }
        env(pid, names, Some(self.0))
    }

    fn holds(&self, pid: u32, file: FileId) -> io::Result<Holds> {
        holds(pid, file)
    }

    fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
        past(Some(self.0)).map_err(|e| NoHold::Failed(e.to_string()))?;
        hold(pid)
    }

    fn signal(&self, hold: &Hold, sig: libc::c_int) -> io::Result<bool> {
        signal(hold, sig)
    }

    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
        signal_child(pid, sig)
    }
}

/// Every process of this account, each row read before `by` has passed, and the parent links
/// of every other account's process the system shows ([`Table::list`]).
#[cfg(target_os = "macos")]
fn list(by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
    listed(by, records(by), &|by| own(by))
}

/// [`list`] from what the read of the whole table gave (`all`), with `own`, this account's
/// rows alone, where that read was refused.
#[cfg(target_os = "macos")]
pub(super) fn listed(by: Option<std::time::Instant>, all: io::Result<Vec<libproc::kinfo::KinfoProc>>, own: &dyn Fn(Option<std::time::Instant>) -> io::Result<Vec<Row>>) -> io::Result<Vec<Row>> {
    let all = match all {
        Ok(all) => all,
        // The system refuses the whole table here (a sandbox): this account's alone, a new
        // read begun only before the deadline, and a chain that passes another account's
        // process stays unknown. Any other failure is the listing's: never an answer.
        Err(e) if matches!(e.raw_os_error(), Some(libc::EPERM | libc::EACCES)) => {
            past(by)?;
            return own(by);
        }
        Err(e) => return Err(e),
    };
    let mut rows = Vec::new();
    for k in &all {
        let pid = k.kp_proc.p_pid.max(0) as u32;
        if k.kp_eproc.e_ucred.cr_uid == me() {
            past(by)?;
            // This account's: read as a row is, its session between two reads of its record.
            if let Some(r) = row(pid, by)?.filter(|r| r.mine) {
                rows.push(r);
            }
        } else {
            let start = (k.kp_proc.p_un.tv_sec.max(0) as u64) * 1_000_000 + k.kp_proc.p_un.tv_usec.max(0) as u64;
            rows.push(Row::foreign(pid, k.kp_eproc.e_ppid.max(0) as u32, start));
        }
    }
    Ok(rows)
}

/// A scan's listing ([`Table::listing`]): the whole table from one read.
#[cfg(target_os = "macos")]
fn listing(by: Option<std::time::Instant>) -> io::Result<Listed> {
    listing_by(by, &mut |by| records(by), &|by| own(by))
}

/// [`listing`] from `whole`, the one attempt at the whole table, and `own`, this account's rows
/// alone, read only where that attempt was refused (a sandbox), and only before `by`.
#[cfg(target_os = "macos")]
pub(super) fn listing_by(by: Option<std::time::Instant>, whole: &mut dyn FnMut(Option<std::time::Instant>) -> io::Result<Vec<libproc::kinfo::KinfoProc>>, own: &dyn Fn(Option<std::time::Instant>) -> io::Result<Vec<Row>>) -> io::Result<Listed> {
    past(by)?;
    match whole(by) {
        Ok(all) => Ok(Listed::Whole(all.iter().map(brief_of).collect())),
        Err(e) if matches!(e.raw_os_error(), Some(libc::EPERM | libc::EACCES)) => {
            past(by)?;
            Ok(Listed::Rows(own(by)?))
        }
        Err(e) => Err(e),
    }
}

/// One record of the whole table as [`Brief`] says it: of another account's process its pid,
/// parent and start alone (6.0, A2).
#[cfg(target_os = "macos")]
fn brief_of(k: &libproc::kinfo::KinfoProc) -> Brief {
    let pid = k.kp_proc.p_pid.max(0) as u32;
    let start = (k.kp_proc.p_un.tv_sec.max(0) as u64) * 1_000_000 + k.kp_proc.p_un.tv_usec.max(0) as u64;
    let parent = k.kp_eproc.e_ppid.max(0) as u32;
    if k.kp_eproc.e_ucred.cr_uid != me() {
        return Brief { pid, start, parent, group: 0, exited: false, mine: false };
    }
    Brief { pid, start, parent, group: k.kp_eproc.e_pgid.max(0) as u32, exited: k.kp_proc.p_stat as u32 == libc::SZOMB, mine: true }
}

#[cfg(not(target_os = "macos"))]
fn listing(by: Option<std::time::Instant>) -> io::Result<Listed> {
    Ok(Listed::Rows(list(by)?))
}

/// Every process of this account alone, each row read before `by` has passed.
#[cfg(target_os = "macos")]
pub(super) fn own(by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for pid in pids()? {
        past(by)?;
        if let Some(r) = row(pid, by)?.filter(|r| r.mine) {
            rows.push(r);
        }
    }
    Ok(rows)
}

/// The record of every process the system shows (macOS: one `KERN_PROC_ALL` read, which an
/// account may make of other accounts' processes; a sandbox may refuse it).
#[cfg(target_os = "macos")]
pub(super) fn records(by: Option<std::time::Instant>) -> io::Result<Vec<libproc::kinfo::KinfoProc>> {
    let mut mib: [libc::c_int; 4] = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_ALL, 0];
    let one = std::mem::size_of::<libproc::kinfo::KinfoProc>();
    // One attempt: the size asked, then the rows; none when the table grew in between.
    let mut attempt = || -> io::Result<Option<Vec<libproc::kinfo::KinfoProc>>> {
        let mut size = 0;
        // SAFETY: a null buffer asks only for the size.
        if unsafe { libc::sysctl(mib.as_mut_ptr(), 4, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let room = size / one + 64;
        // SAFETY: a plain C struct that sysctl fills; zeroed is a valid value of it.
        let mut all: Vec<libproc::kinfo::KinfoProc> = (0..room).map(|_| unsafe { std::mem::zeroed() }).collect();
        let mut size = room * one;
        // SAFETY: the buffer and its size are this vector's own.
        if unsafe { libc::sysctl(mib.as_mut_ptr(), 4, all.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ENOMEM) { Ok(None) } else { Err(e) };
        }
        all.truncate(size / one);
        Ok(Some(all))
    };
    records_by(by, &mut attempt)
}

/// The whole table by `attempt`, asked again a few times while the table grows between its
/// size and its rows.
#[cfg(target_os = "macos")]
pub(super) fn records_by(by: Option<std::time::Instant>, attempt: &mut dyn FnMut() -> io::Result<Option<Vec<libproc::kinfo::KinfoProc>>>) -> io::Result<Vec<libproc::kinfo::KinfoProc>> {
    for k in 0..8 {
        // An attempt is one read (its two calls, the size and the rows, are not parted); one
        // asked again is a new read, begun only before the deadline.
        if k > 0 {
            past(by)?;
        }
        if let Some(all) = attempt()? {
            return Ok(all);
        }
    }
    Err(io::Error::other("the process table kept growing while it was read"))
}

/// Every process of this account, each row read before `by` has passed, and the parent links
/// of every other account's process the system shows ([`Table::list`]): one whose row cannot
/// be read is left out (`hidepid`), never a failure of the whole.
#[cfg(target_os = "linux")]
fn list(by: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
    gather(&pids()?, by, &|pid| read_row(pid, by))
}

/// Why one row could not be read: the error, and whether the read had shown the process to
/// be another account's (then it is a hole in the listing, never its failure).
#[derive(Debug)]
pub(super) struct Unread {
    pub foreign: bool,
    pub error: io::Error,
}

/// The rows of `pids`, each from one read by `read` (account, fields and gone together),
/// each begun before `by` has passed.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn gather(pids: &[u32], by: Option<std::time::Instant>, read: &dyn Fn(u32) -> Result<Option<Row>, Unread>) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for &pid in pids {
        past(by)?;
        match read(pid) {
            Ok(Some(r)) => rows.push(r),
            Ok(None) => {}
            // Another account's row that cannot be read: a hole in the chains, never the
            // listing's failure. This account's: the listing fails.
            Err(Unread { foreign: true, .. }) => {}
            Err(u) => return Err(u.error),
        }
    }
    Ok(rows)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn list(_: Option<std::time::Instant>) -> io::Result<Vec<Row>> {
    Err(io::Error::other("no process table on this system"))
}

/// The variables `names` of `pid` from one read of its environment (6.0, A4; R2): their
/// values when the read is complete and unambiguous, else what the table shows of the process.
fn env(pid: u32, names: &[&str], by: Option<std::time::Instant>) -> Env {
    let mut found = Found::new(names);
    let read = environment(pid, by, &mut |v| found.take(v));
    // Whether it went, or what the system would not show, or the read failed: the error says
    // which, and the table says whether it is still there. Asked only while time remains.
    let there = || match past(by).and_then(|()| row(pid, by)) {
        Ok(Some(r)) => Ok(!r.exited),
        Ok(None) => Ok(false),
        Err(e) => Err(e),
    };
    match read {
        Ok(()) => found.values(),
        Err(Refusal::Refused) => match there() {
            Ok(true) => Env::Unreadable,
            Ok(false) => Env::Gone,
            Err(e) => Env::Failed(format!("its environment was not shown and its row cannot be read: {e}")),
        },
        Err(Refusal::NotThere(e)) => match there() {
            Ok(false) => Env::Gone,
            Ok(true) => Env::Failed(format!("its environment cannot be read: {e}")),
            Err(x) => Env::Failed(format!("its environment cannot be read ({e}), nor its row: {x}")),
        },
        Err(Refusal::Failed(e)) => Env::Failed(format!("its environment cannot be read: {e}")),
    }
}

/// What one read of an environment shows of the names asked for: each one's bytes, and
/// whether any of them was shown twice with two values, or with bytes that are not text.
struct Found {
    wants: Vec<Vec<u8>>,
    values: Vec<Option<Vec<u8>>>,
    ambiguous: bool,
}

impl Found {
    fn new(names: &[&str]) -> Found {
        Found { wants: names.iter().map(|n| format!("{n}=").into_bytes()).collect(), values: vec![None; names.len()], ambiguous: false }
    }

    /// One variable of the read, `NAME=value` bytes.
    fn take(&mut self, v: &[u8]) {
        for (i, w) in self.wants.iter().enumerate() {
            if let Some(rest) = v.strip_prefix(w.as_slice()) {
                match &self.values[i] {
                    None => self.values[i] = Some(rest.to_vec()),
                    Some(seen) if seen != rest => self.ambiguous = true,
                    Some(_) => {}
                }
            }
        }
    }

    /// The values; none at all (no read) when a name asked for was shown two ways, or not as
    /// text: a read that shows two values shows none (A4).
    fn values(self) -> Env {
        if self.ambiguous {
            return Env::Unreadable;
        }
        let mut out = Vec::with_capacity(self.values.len());
        for v in self.values {
            match v.map(String::from_utf8).transpose() {
                Ok(v) => out.push(v),
                Err(_) => return Env::Unreadable,
            }
        }
        Env::Values(out)
    }
}

fn hold(pid: u32) -> Result<Hold, NoHold> {
    let p = libc::pid_t::try_from(pid).ok().filter(|p| *p > 0).ok_or_else(|| NoHold::Failed(format!("{pid} is no process's number")))?;
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::{FromRawFd, OwnedFd};
        // SAFETY: pidfd_open takes one positive pid and no flags.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, p, 0u32) };
        if fd < 0 {
            let e = io::Error::last_os_error();
            return Err(match e.raw_os_error() {
                Some(libc::ESRCH) => NoHold::Gone,
                Some(libc::ENOSYS) => NoHold::NoDescriptor,
                _ => NoHold::Failed(e.to_string()),
            });
        }
        // SAFETY: a new descriptor the call gave this process.
        Ok(Hold { pid, fd: Some(unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) }) })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = p;
        Ok(Hold { pid })
    }
}

fn signal(hold: &Hold, sig: libc::c_int) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        // No send by number on Linux (A3).
        let Some(fd) = &hold.fd else { return Err(io::Error::other("no pid descriptor")) };
        // SAFETY: an open pid descriptor; a null siginfo is the default sender's.
        sent(unsafe { libc::syscall(libc::SYS_pidfd_send_signal, fd.as_raw_fd(), sig, std::ptr::null::<libc::siginfo_t>(), 0u32) })
    }
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: a positive pid addresses one process, whose identity was just read again.
        sent(unsafe { libc::kill(hold.pid as libc::pid_t, sig) } as libc::c_long)
    }
}

fn signal_child(pid: u32, sig: libc::c_int) -> io::Result<bool> {
    // SAFETY: this process's own child, held unreaped: its pid names nothing else.
    sent(unsafe { libc::kill(pid as libc::pid_t, sig) } as libc::c_long)
}

/// The boot (6.0, A3; 2.4): a failed read is an error, never a value.
#[cfg(target_os = "linux")]
pub fn boot() -> io::Result<String> {
    let s = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let s = s.trim();
    if s.is_empty() {
        return Err(io::Error::other("the boot id is empty"));
    }
    Ok(s.to_owned())
}

#[cfg(target_os = "macos")]
pub fn boot() -> io::Result<String> {
    let name = c"kern.bootsessionuuid";
    let mut buf = [0u8; 128];
    let mut len = buf.len();
    // SAFETY: the buffer and its length are this function's own; the name is NUL-ended.
    if unsafe { libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let s = String::from_utf8_lossy(&buf[..len.min(buf.len())]);
    let s = s.trim_end_matches('\0').trim();
    if s.is_empty() {
        return Err(io::Error::other("kern.bootsessionuuid is empty"));
    }
    Ok(s.to_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn boot() -> io::Result<String> {
    Err(io::Error::other("no boot id on this system"))
}

#[cfg(target_os = "macos")]
fn pids() -> io::Result<Vec<u32>> {
    libproc::processes::pids_by_type(libproc::processes::ProcFilter::ByUID { uid: me() })
}

#[cfg(target_os = "linux")]
fn pids() -> io::Result<Vec<u32>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir("/proc")? {
        if let Some(pid) = e?.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) {
            out.push(pid);
        }
    }
    Ok(out)
}


/// The record of `pid` (macOS): its start, parent, group, account and state; none for no
/// such process.
#[cfg(target_os = "macos")]
#[allow(clippy::type_complexity)]
fn record(pid: u32) -> io::Result<Option<(u64, u32, u32, bool, bool, String)>> {
    let mut mib: [libc::c_int; 4] = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid as libc::c_int];
    // SAFETY: a plain C struct that sysctl fills; zeroed is a valid value of it.
    let mut info: libproc::kinfo::KinfoProc = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libproc::kinfo::KinfoProc>();
    // SAFETY: the buffer and its size are this struct's own.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 4, std::ptr::addr_of_mut!(info).cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if size == 0 || info.kp_proc.p_pid as u32 != pid {
        return Ok(None);
    }
    let start = (info.kp_proc.p_un.tv_sec.max(0) as u64) * 1_000_000 + info.kp_proc.p_un.tv_usec.max(0) as u64;
    let exited = info.kp_proc.p_stat as u32 == libc::SZOMB;
    let comm: Vec<u8> = info.kp_proc.p_comm.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    let name = String::from_utf8_lossy(&comm).into_owned();
    Ok(Some((start, info.kp_eproc.e_ppid.max(0) as u32, info.kp_eproc.e_pgid.max(0) as u32, info.kp_eproc.e_ucred.cr_uid == me(), exited, name)))
}

#[cfg(target_os = "macos")]
fn row(pid: u32, by: Option<std::time::Instant>) -> io::Result<Option<Row>> {
    let Some((start, parent, group, mine, exited, name)) = record(pid)? else { return Ok(None) };
    if !mine {
        // Another account's: its pid, parent and start, nothing else asked of it (6.0, A2).
        return Ok(Some(Row::foreign(pid, parent, start)));
    }
    past(by)?;
    // SAFETY: getsid takes a pid and touches no memory.
    let sid = unsafe { libc::getsid(pid as libc::pid_t) };
    if sid < 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            // An exited process, not reaped yet, has no session to give: it is there, exited.
            Some(libc::ESRCH) if exited => Ok(Some(Row { pid, start, parent, group, session: 0, exited, mine, name })),
            Some(libc::ESRCH) => Ok(None),
            _ => Err(e),
        };
    }
    past(by)?;
    // The session belongs to the process the record named only if it is still that one.
    match record(pid)? {
        Some((again, ..)) if again == start => {}
        _ => return Ok(None),
    }
    Ok(Some(Row { pid, start, parent, group, session: sid as u32, exited, mine, name }))
}

#[cfg(target_os = "linux")]
fn row(pid: u32, by: Option<std::time::Instant>) -> io::Result<Option<Row>> {
    read_row(pid, by).map_err(|u| u.error)
}

/// One read of `/proc/<pid>`: its account, its fields and whether it is gone, together. Of
/// another account's process its pid, parent and start alone. A read that fails says whether
/// it had shown the process to be another account's; one begun past the deadline is no hole.
#[cfg(target_os = "linux")]
fn read_row(pid: u32, by: Option<std::time::Instant>) -> Result<Option<Row>, Unread> {
    use std::os::unix::fs::MetadataExt;
    let dir = format!("/proc/{pid}");
    let owner = match std::fs::metadata(&dir) {
        Ok(m) => m.uid(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Unread { foreign: false, error }),
    };
    let foreign = owner != me();
    past(by).map_err(|error| Unread { foreign: false, error })?;
    // Bytes, not text: the name is whatever bytes the process gave itself.
    let bytes = match std::fs::read(format!("{dir}/stat")) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => return Ok(None),
        Err(error) => return Err(Unread { foreign, error }),
    };
    let Some(s) = read_stat(pid, &bytes, || {
        past(by)?;
        std::fs::metadata(&dir).map(|_| ())
    }).map_err(|error| Unread { foreign, error })? else { return Ok(None) };
    let start = s.ticks * 1_000_000 / procfs::ticks_per_second();
    if foreign {
        return Ok(Some(Row::foreign(pid, s.parent, start)));
    }
    Ok(Some(Row { pid, start, parent: s.parent, group: s.group, session: s.session, exited: s.exited(), mine: true, name: comm(&bytes) }))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn row(_: u32, _: Option<std::time::Instant>) -> io::Result<Option<Row>> {
    Err(io::Error::other("no process table on this system"))
}

/// The fields of a Linux `/proc/<pid>/stat` that a row takes, all from that one record.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Stat {
    pub ticks: u64,
    pub parent: u32,
    pub group: u32,
    pub session: u32,
    /// Its state, `R`, `S`, `Z`, `X` and so on.
    pub state: char,
    /// The count of its threads (`num_threads`, the same count `status` gives as `Threads`).
    pub threads: u64,
}

impl Stat {
    /// Whether the process has ended: `X` (dead); or `Z` with no other thread. A leader that
    /// exited while another of its threads runs shows `Z` too (measured), and the process
    /// lives.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn exited(&self) -> bool {
        self.state == 'X' || (self.state == 'Z' && self.threads <= 1)
    }
}

/// The name of a Linux `/proc/<pid>/stat` record: what stands between its first opening and
/// its last closing bracket, its bytes as text where they are not (lossily).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn comm(bytes: &[u8]) -> String {
    let (Some(open), Some(close)) = (bytes.iter().position(|b| *b == b'('), bytes.iter().rposition(|b| *b == b')')) else { return String::new() };
    bytes.get(open + 1..close).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default()
}

/// `pid (name) state ppid pgrp session ...`: the name may hold any bytes, brackets and spaces
/// among them, and need not be UTF-8, so the fields are counted from its last closing bracket,
/// and only what follows it is read as text.
#[cfg(any(target_os = "linux", test))]
pub(super) fn read_stat(pid: u32, bytes: &[u8], directory: impl FnOnce() -> io::Result<()>) -> io::Result<Option<Stat>> {
    let invalid = || io::Error::other(format!("/proc/{pid}/stat makes no sense"));
    let close = bytes.iter().rposition(|b| *b == b')').ok_or_else(invalid)?;
    let rest = std::str::from_utf8(&bytes[close + 1..]).map_err(|_| invalid())?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    if let Some(s) = stat_fields(&f) {
        return Ok(Some(s));
    }

    // Linux do_task_stat samples state before lock_task_sighand. If release_task
    // cleared sighand, even R can come with 0, -1, -1 and zero threads. A non-leader
    // exec releases the old leader too, so only a missing directory proves an exit.
    // Require the whole record through exit_code (field 52). The numeric fields
    // include both signed values and unsigned longs.
    if f.len() < 52 - 2 || f[1..4] != ["0", "-1", "-1"] || f[17] != "0" {
        return Err(invalid());
    }
    if !bytes[..close].starts_with(format!("{pid} (").as_bytes()) || !bytes.ends_with(b"\n")
        || f[0].len() != 1 || f[19].parse::<u64>().is_err() || !f[1..].iter().all(|n| n.parse::<i128>().is_ok()) {
        return Err(invalid());
    }
    match directory() {
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => Ok(None),
        Err(e) => Err(e),
        Ok(()) => Err(io::Error::other(format!("task {pid} was released but /proc/{pid} still exists"))),
    }
}

#[cfg(any(target_os = "linux", test))]
fn stat_fields(f: &[&str]) -> Option<Stat> {
    let num = |i: usize| f.get(i).and_then(|s| s.parse::<u64>().ok());
    let mut state = f.first()?.chars();
    let (Some(state), None) = (state.next(), state.next()) else { return None };
    // Fields 3 (state) on: field n is `f[n - 3]`.
    Some(Stat {
        ticks: num(19)?,
        parent: u32::try_from(num(1)?).ok()?,
        group: u32::try_from(num(2)?).ok()?,
        session: u32::try_from(num(3)?).ok()?,
        state,
        threads: num(17)?,
    })
}

/// Why one read of an environment gave no variables (A4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No complete, unambiguous read: what the system would not show (withheld, refused, not
    /// now), or a read that was empty, cut, or more than one way.
    Refused,
    /// The process was not found: gone, if its row says so too.
    NotThere(String),
    /// Anything else: the read failed.
    Failed(String),
}

/// What an error of the environment's read is, by the system's own errno: only "no such
/// process" may be a process gone; what the system gives for a process it will not or cannot
/// show now is no read (Linux `EACCES`, `EPERM`: not dumpable, another account's, ending, a
/// zombie, a kernel thread; macOS `EINVAL`, `EIO`: another account's, a zombie, an exec or an
/// exit under way); every other error is a failed read.
pub fn refusal(errno: Option<i32>, text: String) -> Refusal {
    #[cfg(target_os = "linux")]
    let (refused, missing): (&[i32], &[i32]) = (&[libc::EACCES, libc::EPERM], &[libc::ENOENT, libc::ESRCH]);
    #[cfg(target_os = "macos")]
    let (refused, missing): (&[i32], &[i32]) = (&[libc::EINVAL, libc::EIO], &[libc::ESRCH]);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let (refused, missing): (&[i32], &[i32]) = (&[], &[]);
    match errno {
        Some(e) if refused.contains(&e) => Refusal::Refused,
        Some(e) if missing.contains(&e) => Refusal::NotThere(text),
        _ => Refusal::Failed(text),
    }
}

/// The variables at the start of `r`, when their end is in it: each ended by its NUL, the
/// list by an empty string (the NUL after the last one, which the system's record has before
/// the strings that follow the environment). None when `r` stops before that end.
fn ended(mut r: &[u8]) -> Option<Vec<&[u8]>> {
    let mut vars = Vec::new();
    loop {
        match r.first()? {
            0 => return Some(vars),
            _ => {
                let end = r.iter().position(|b| *b == 0)?;
                vars.push(&r[..end]);
                r = &r[end + 1..];
            }
        }
    }
}

/// The variables of a macOS `KERN_PROCARGS2` record of `got` bytes, read into a buffer of
/// `room` bytes, of a process whose pointers are `pointer` bytes, when the record shows its
/// whole environment one way; or why not. The record: `argc` (four bytes), the executable's
/// path ended by a NUL and padded with NULs, `argc` arguments each ended by a NUL, the
/// environment's variables each ended by a NUL, an empty string, and the rest of the strings
/// the system puts there. **The read is complete only when the environment's end, that empty
/// string, is in the record** (R2): the system withholds an environment by cutting the record
/// after the arguments (`sysctl_procargsx`, `omit_env_vars`), and may cut it a little later
/// than they end, so a record that stops before the environment's end shows a part or none.
///
/// **An empty argument right after the path is a NUL like the padding's**, so the record
/// alone does not say where the arguments begin. The padding is the system's alignment of
/// the path to the process's pointer size (`exec_extract_strings`, and measured: sidecar.md
/// 6.2): the one reading whose padding is that is the record's. A record that fits no such
/// reading (fewer NULs than the alignment asks) is read every way it admits, each count of
/// leading empty arguments the NULs after the path may hold (at most `argc`), and shows its
/// environment only when every reading gives the same complete one.
///
/// A record short of its frame is a failed read: one that filled its buffer (the system then
/// gives the end of the region and loses its start), a negative `argc`, a path without its
/// NUL, or arguments that no reading can end.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn procargs(bytes: &[u8], room: usize, pointer: usize) -> Result<Vec<&[u8]>, Refusal> {
    let bad = |why: &str| Refusal::Failed(format!("its arguments' record of {} bytes is not whole: {why}", bytes.len()));
    if bytes.len() >= room {
        return Err(bad("it filled its buffer and may have been cut"));
    }
    let (argc, rest) = bytes.split_first_chunk::<4>().ok_or_else(|| bad("no count of arguments"))?;
    let argc = usize::try_from(i32::from_ne_bytes(*argc)).map_err(|_| bad("a negative count of arguments"))?;
    let path = rest.iter().position(|b| *b == 0).ok_or_else(|| bad("the executable's path has no end"))?;
    let after = &rest[path + 1..];
    // The NULs after the path's own: its padding, then any empty leading arguments.
    let nuls = after.iter().position(|b| *b != 0).unwrap_or(after.len());
    let align = pointer.max(1);
    let aligned = (align - (path + 1) % align) % align;
    let pads: Vec<usize> = if aligned <= nuls { vec![aligned] } else { (nuls - nuls.min(argc)..=nuls).collect() };
    // Where each reading's arguments end, if they do; then its environment, if that ends.
    let ends: Vec<Option<&[u8]>> = pads
        .iter()
        .map(|&pad| (0..argc).try_fold(&after[pad..], |r, _| r.iter().position(|b| *b == 0).map(|end| &r[end + 1..])))
        .collect();
    if ends.iter().all(Option::is_none) {
        return Err(bad("no reading of its arguments ends them"));
    }
    let readings: Vec<Option<Vec<&[u8]>>> = ends.into_iter().map(|r| r.and_then(ended)).collect();
    match readings.split_first() {
        Some((Some(first), rest)) if rest.iter().all(|r| r.as_ref() == Some(first)) => Ok(first.clone()),
        _ => Err(Refusal::Refused),
    }
}

/// Each variable of `pid`'s environment, as `NAME=value` bytes, given to `each`, from one
/// complete read; or why there is none ([`refusal`], [`procargs`]).
#[cfg(target_os = "macos")]
fn environment(pid: u32, by: Option<std::time::Instant>, each: &mut dyn FnMut(&[u8])) -> Result<(), Refusal> {
    let failed = || {
        let e = io::Error::last_os_error();
        refusal(e.raw_os_error(), e.to_string())
    };
    // One call into a buffer of the system's bound on arguments and environment (its record
    // is never longer), one byte more, so that a record that fills it is known to be cut; and
    // no size asked first, which an exec between the two calls would make wrong.
    static ROOM: std::sync::OnceLock<Result<usize, String>> = std::sync::OnceLock::new();
    let room = ROOM
        .get_or_init(|| {
            let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
            let mut max: libc::c_int = 0;
            let mut size = std::mem::size_of::<libc::c_int>();
            // SAFETY: one int, its own size.
            let r = unsafe { libc::sysctl(mib.as_mut_ptr(), 2, std::ptr::addr_of_mut!(max).cast(), &mut size, std::ptr::null_mut(), 0) };
            if r != 0 {
                return Err(format!("the system's bound on arguments cannot be read: {}", io::Error::last_os_error()));
            }
            usize::try_from(max).map(|m| m + 1).map_err(|_| format!("the system's bound on arguments is {max}"))
        })
        .clone()
        .map_err(Refusal::Failed)?;
    // The process's pointer size, which its record's padding is aligned to: its own record
    // says whether it is a 64-bit process.
    past(by).map_err(|e| Refusal::Failed(e.to_string()))?;
    let pointer = match pointer(pid) {
        Ok(Some(p)) => p,
        Ok(None) => return Err(Refusal::NotThere(format!("no process {pid}"))),
        Err(e) => return Err(refusal(e.raw_os_error(), e.to_string())),
    };
    past(by).map_err(|e| Refusal::Failed(e.to_string()))?;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut bytes = vec![0u8; room];
    let mut len = room;
    // SAFETY: the call fills at most `len` bytes of the buffer and says how many.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 3, bytes.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return Err(failed());
    }
    bytes.truncate(len);
    procargs(&bytes, room, pointer)?.into_iter().for_each(each);
    Ok(())
}

/// `P_LP64` of `<sys/proc.h>`: a process of 64-bit pointers.
#[cfg(target_os = "macos")]
const P_LP64: i32 = 0x0000_0004;

/// The size of `pid`'s pointers (macOS), by its record's `P_LP64`; none for no such process.
#[cfg(target_os = "macos")]
fn pointer(pid: u32) -> io::Result<Option<usize>> {
    let mut mib: [libc::c_int; 4] = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid as libc::c_int];
    // SAFETY: a plain C struct that sysctl fills; zeroed is a valid value of it.
    let mut info: libproc::kinfo::KinfoProc = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libproc::kinfo::KinfoProc>();
    // SAFETY: the buffer and its size are this struct's own.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 4, std::ptr::addr_of_mut!(info).cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if size == 0 || info.kp_proc.p_pid as u32 != pid {
        return Ok(None);
    }
    Ok(Some(if info.kp_proc.p_flag & P_LP64 != 0 { 8 } else { 4 }))
}

/// The same on Linux: `/proc/<pid>/environ`, complete when it is not empty and ends where its
/// last variable does. An empty read (an empty environment, an exec before or while its
/// tables are written, a process ending) and a refusal show nothing.
#[cfg(target_os = "linux")]
fn environment(pid: u32, _: Option<std::time::Instant>, each: &mut dyn FnMut(&[u8])) -> Result<(), Refusal> {
    match std::fs::read(format!("/proc/{pid}/environ")) {
        Ok(bytes) if bytes.last() == Some(&0) => {
            bytes.split(|&b| b == 0).filter(|s| !s.is_empty()).for_each(each);
            Ok(())
        }
        Ok(_) => Err(Refusal::Refused),
        Err(e) => Err(refusal(e.raw_os_error(), e.to_string())),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn environment(_: u32, _: Option<std::time::Instant>, _: &mut dyn FnMut(&[u8])) -> Result<(), Refusal> {
    Err(Refusal::Failed("no process environment on this system".into()))
}

/// `struct proc_fileinfo` of `<sys/proc_info.h>`.
#[cfg(target_os = "macos")]
#[repr(C)]
struct ProcFileInfo {
    fi_openflags: u32,
    fi_status: u32,
    fi_offset: libc::off_t,
    fi_type: i32,
    fi_guardflags: u32,
}

/// `struct vnode_fdinfo` of `<sys/proc_info.h>`, the answer of `PROC_PIDFDVNODEINFO`.
#[cfg(target_os = "macos")]
#[repr(C)]
struct VnodeFdInfo {
    pfi: ProcFileInfo,
    pvi: libc::vnode_info,
}

#[cfg(target_os = "macos")]
const PROC_PIDFDVNODEINFO: libc::c_int = 1;

/// Whether `pid` holds a descriptor of `file` (macOS): the system's list of its descriptors,
/// and of each that is a file, the device and the inode.
#[cfg(target_os = "macos")]
fn holds(pid: u32, file: FileId) -> io::Result<Holds> {
    let p = pid as libc::c_int;
    let gone = |e: &io::Error| e.raw_os_error() == Some(libc::ESRCH) || record(pid).is_ok_and(|r| r.is_none_or(|r| r.4));
    // SAFETY: with no buffer, proc_pidinfo answers the size the list needs.
    let need = unsafe { libc::proc_pidinfo(p, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need <= 0 {
        let e = io::Error::last_os_error();
        return if gone(&e) { Ok(Holds::Gone) } else { Err(e) };
    }
    let size = std::mem::size_of::<libc::proc_fdinfo>();
    // Room for what may be opened between the two calls.
    let mut room = vec![libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 }; need as usize / size + 64];
    let bytes = (room.len() * size) as libc::c_int;
    // SAFETY: the buffer and its size are this function's own.
    let got = unsafe { libc::proc_pidinfo(p, libc::PROC_PIDLISTFDS, 0, room.as_mut_ptr().cast(), bytes) };
    if got <= 0 {
        let e = io::Error::last_os_error();
        return if gone(&e) { Ok(Holds::Gone) } else { Err(e) };
    }
    if got >= bytes {
        return Err(io::Error::other("the list of descriptors may be cut short"));
    }
    for fd in &room[..got as usize / size] {
        if fd.proc_fdtype as libc::c_int != libc::PROX_FDTYPE_VNODE {
            continue;
        }
        // SAFETY: a zeroed plain C struct the call fills, with its own size.
        let mut info: VnodeFdInfo = unsafe { std::mem::zeroed() };
        let want = std::mem::size_of::<VnodeFdInfo>() as libc::c_int;
        let n = unsafe { libc::proc_pidfdinfo(p, fd.proc_fd, PROC_PIDFDVNODEINFO, std::ptr::addr_of_mut!(info).cast(), want) };
        if n != want {
            let e = io::Error::last_os_error();
            // A descriptor closed between the list and this read is not the file.
            if e.raw_os_error() == Some(libc::EBADF) {
                continue;
            }
            return if gone(&e) { Ok(Holds::Gone) } else { Err(e) };
        }
        let st = &info.pvi.vi_stat;
        if u64::from(st.vst_dev) == file.dev && st.vst_ino == file.ino {
            return Ok(Holds::Yes);
        }
    }
    Ok(Holds::No)
}

/// The same on Linux: `/proc/<pid>/fd`, each followed to its file.
#[cfg(target_os = "linux")]
fn holds(pid: u32, file: FileId) -> io::Result<Holds> {
    use std::os::unix::fs::MetadataExt;
    let dir = match std::fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(d) => d,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Holds::Gone),
        Err(e) => return Err(e),
    };
    for e in dir {
        let e = e?;
        match std::fs::metadata(e.path()) {
            Ok(m) if m.dev() == file.dev && m.ino() == file.ino => return Ok(Holds::Yes),
            Ok(_) => {}
            // Closed between the list and this read.
            Err(x) if x.kind() == io::ErrorKind::NotFound => {}
            Err(x) => return Err(x),
        }
    }
    Ok(Holds::No)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn holds(_: u32, _: FileId) -> io::Result<Holds> {
    Err(io::Error::other("no process table on this system"))
}
