//! The process table, as rule A reads it (sidecar.md 6.0): the boot, every process of this
//! account, one variable of one process with its four answers, whether a process holds a
//! descriptor of a file, and the hold and the signal a send goes through. Behind one trait,
//! [`Table`]: [`System`] is the machine's; under `testing` a test scripts one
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
}

/// One named variable of one process (6.0, A4): four answers, kept apart. Only the first is
/// a tie, and only the first is evidence against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Var {
    /// Its value.
    Value(String),
    /// The environment is readable and has no such variable.
    Absent,
    /// The environment cannot be read: withheld (macOS, a restricted binary such as the
    /// system's own), refused (Linux, a process that is not dumpable), or empty, which is the
    /// same. Only what the system positively shows to be one of these is this ([`Refusal`]).
    Unreadable,
    /// The process is gone.
    Gone,
    /// The read failed (A4: a failed read is never an answer): nothing is known of it, and
    /// nothing may be decided on it.
    Failed(String),
}

/// Several named variables of one process, from **one read of its environment** (6.0, A4;
/// a decision is never made of two images of it): the value of each, none where the
/// readable environment has no such variable; or why there are none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Env {
    Values(Vec<Option<String>>),
    /// The values under each reading of one read that admits more than one, which differ
    /// (macOS: a record that does not say where its arguments end, [`procargs`]). **A value
    /// is a tie only under every reading, and evidence against under any** ([`Env::seen`]).
    Readings(Vec<Vec<Option<String>>>),
    Unreadable,
    Gone,
    Failed(String),
    /// The system could not show it at this moment, the process still listed (macOS: no task,
    /// map or stack to read, as in an exec or an exit). No answer: read again while the
    /// process is the same one and time remains, and a failed read if it stays so.
    Unavailable(String),
}

impl Env {
    /// Every value the `i`-th name has under any reading: what may be evidence against.
    pub fn seen(&self, i: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all: Vec<&Vec<Option<String>>> = match self {
            Env::Values(v) => vec![v],
            Env::Readings(r) => r.iter().collect(),
            _ => Vec::new(),
        };
        for v in all {
            if let Some(Some(x)) = v.get(i)
                && !out.contains(x)
            {
                out.push(x.clone());
            }
        }
        out
    }

    /// The answer for the `i`-th name asked.
    pub fn var(&self, i: usize) -> Var {
        match self {
            Env::Values(v) => v.get(i).cloned().flatten().map_or(Var::Absent, Var::Value),
            // The same under every reading, or no answer.
            Env::Readings(r) => {
                let first = r.first().and_then(|v| v.get(i)).cloned().flatten();
                if r.iter().all(|v| v.get(i).cloned().flatten() == first) {
                    first.map_or(Var::Absent, Var::Value)
                } else {
                    Var::Failed("its arguments' record admits readings that differ on it".into())
                }
            }
            Env::Unreadable => Var::Unreadable,
            Env::Gone => Var::Gone,
            Env::Failed(e) | Env::Unavailable(e) => Var::Failed(e.clone()),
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
    /// Every process of this account; an error once `by` has passed, before the next row is
    /// read.
    fn list(&self, by: Option<std::time::Instant>) -> io::Result<Vec<Row>>;
    /// One process, read again; none when no process has that pid.
    fn row(&self, pid: u32) -> io::Result<Option<Row>>;
    /// The variables `names` of one process, from one read of its environment.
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

/// Said of what the close's time ran out on, before it was read or checked.
pub(crate) const LATE: &str = "the close's time ran out before it was checked";

/// The machine's own table.
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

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
        let mut rows = Vec::new();
        for pid in pids()? {
            if by.is_some_and(|b| std::time::Instant::now() >= b) {
                return Err(io::Error::other(LATE));
            }
            if let Some(r) = self.row(pid)?.filter(|r| r.mine) {
                rows.push(r);
            }
        }
        Ok(rows)
    }

    fn row(&self, pid: u32) -> io::Result<Option<Row>> {
        row(pid)
    }

    fn env(&self, pid: u32, names: &[&str]) -> Env {
        let wants: Vec<String> = names.iter().map(|n| format!("{n}=")).collect();
        // The values under each reading of the one read.
        let mut readings: Vec<Vec<Option<String>>> = Vec::new();
        let read = environment(pid, &mut |k, v| {
            while readings.len() <= k {
                readings.push(vec![None; names.len()]);
            }
            for (i, w) in wants.iter().enumerate() {
                if readings[k][i].is_none()
                    && let Some(rest) = v.strip_prefix(w.as_bytes())
                {
                    readings[k][i] = Some(String::from_utf8_lossy(rest).into_owned());
                }
            }
        });
        // Whether it went, the system refused, or the read failed: the error says which, and
        // the table says whether it is still there.
        let there = || match self.row(pid) {
            Ok(Some(r)) => Ok(!r.exited),
            Ok(None) => Ok(false),
            Err(e) => Err(e),
        };
        match read {
            Ok(n) => {
                readings.resize(n.max(1), vec![None; names.len()]);
                readings.dedup();
                if readings.len() == 1 { Env::Values(readings.remove(0)) } else { Env::Readings(readings) }
            }
            Err(Refusal::Refused) => match there() {
                Ok(true) => Env::Unreadable,
                Ok(false) => Env::Gone,
                Err(e) => Env::Failed(format!("its environment was refused and its row cannot be read: {e}")),
            },
            Err(Refusal::NotThere(e)) => match there() {
                Ok(false) => Env::Gone,
                Ok(true) => Env::Failed(format!("its environment cannot be read: {e}")),
                Err(x) => Env::Failed(format!("its environment cannot be read ({e}), nor its row: {x}")),
            },
            Err(Refusal::Unavailable(e)) => match there() {
                Ok(true) => Env::Unavailable(format!("its environment could not be shown: {e}")),
                Ok(false) => Env::Gone,
                Err(x) => Env::Failed(format!("its environment could not be shown ({e}), nor its row read: {x}")),
            },
            Err(Refusal::Failed(e)) => Env::Failed(format!("its environment cannot be read: {e}")),
        }
    }

    fn holds(&self, pid: u32, file: FileId) -> io::Result<Holds> {
        holds(pid, file)
    }

    fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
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

    fn signal(&self, hold: &Hold, sig: libc::c_int) -> io::Result<bool> {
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

    fn signal_child(&self, pid: u32, sig: libc::c_int) -> io::Result<bool> {
        // SAFETY: this process's own child, held unreaped: its pid names nothing else.
        sent(unsafe { libc::kill(pid as libc::pid_t, sig) } as libc::c_long)
    }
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

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn pids() -> io::Result<Vec<u32>> {
    Err(io::Error::other("no process table on this system"))
}

/// The record of `pid` (macOS): its start, parent, group, account and state; none for no
/// such process.
#[cfg(target_os = "macos")]
fn record(pid: u32) -> io::Result<Option<(u64, u32, u32, bool, bool)>> {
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
    Ok(Some((start, info.kp_eproc.e_ppid.max(0) as u32, info.kp_eproc.e_pgid.max(0) as u32, info.kp_eproc.e_ucred.cr_uid == me(), exited)))
}

#[cfg(target_os = "macos")]
fn row(pid: u32) -> io::Result<Option<Row>> {
    let Some((start, parent, group, mine, exited)) = record(pid)? else { return Ok(None) };
    // SAFETY: getsid takes a pid and touches no memory.
    let sid = unsafe { libc::getsid(pid as libc::pid_t) };
    if sid < 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            // An exited process, not reaped yet, has no session to give: it is there, exited.
            Some(libc::ESRCH) if exited => Ok(Some(Row { pid, start, parent, group, session: 0, exited, mine })),
            Some(libc::ESRCH) => Ok(None),
            // Another account's, which `getsid` does not answer for.
            Some(libc::EPERM) if !mine => Ok(Some(Row { pid, start, parent, group, session: 0, exited, mine })),
            _ => Err(e),
        };
    }
    // The session belongs to the process the record named only if it is still that one.
    match record(pid)? {
        Some((again, ..)) if again == start => {}
        _ => return Ok(None),
    }
    Ok(Some(Row { pid, start, parent, group, session: sid as u32, exited, mine }))
}

#[cfg(target_os = "linux")]
fn row(pid: u32) -> io::Result<Option<Row>> {
    use std::os::unix::fs::MetadataExt;
    let dir = format!("/proc/{pid}");
    let owner = match std::fs::metadata(&dir) {
        Ok(m) => m.uid(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Bytes, not text: the name is whatever bytes the process gave itself.
    let bytes = match std::fs::read(format!("{dir}/stat")) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => return Ok(None),
        Err(e) => return Err(e),
    };
    let s = stat(&bytes).ok_or_else(|| io::Error::other(format!("/proc/{pid}/stat makes no sense")))?;
    // A zombie leader is the process's end only when no other thread of it runs: a leader
    // that exited while another thread runs shows `Z` too (measured), and the process lives.
    let threads = if s.exited {
        match std::fs::read(format!("{dir}/status")) {
            Ok(b) => Some(threads(&b).ok_or_else(|| io::Error::other(format!("/proc/{pid}/status names no count of threads")))?),
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => return Ok(None),
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    Ok(Some(Row { pid, start: s.ticks * 1_000_000 / procfs::ticks_per_second(), parent: s.parent, group: s.group, session: s.session, exited: exited(&s, threads), mine: owner == me() }))
}

/// Whether a Linux process has ended, by its leader's `stat` and, for a leader that is a
/// zombie, the count of its threads (`/proc/<pid>/status`): `X`; or `Z` with no other thread.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn exited(s: &Stat, threads: Option<u64>) -> bool {
    s.exited && threads.is_none_or(|n| n <= 1)
}

/// The `Threads:` count of a Linux `/proc/<pid>/status`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn threads(status: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(status).ok()?;
    text.lines().find_map(|l| l.strip_prefix("Threads:")).and_then(|n| n.trim().parse().ok())
}

/// The fields of a Linux `/proc/<pid>/stat` that a row takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Stat {
    pub ticks: u64,
    pub parent: u32,
    pub group: u32,
    pub session: u32,
    pub exited: bool,
    /// `PF_EXITING` (it is ending: set before its memory is let go, and kept) or `PF_KTHREAD`.
    pub ending: bool,
    pub kernel: bool,
    /// Where its environment's strings begin and end (`env_start`, `env_end`): 0 when the
    /// reader may not see them, it has no memory, or an exec has not set them yet.
    pub env: (u64, u64),
}

/// `pid (name) state ppid pgrp session ...`: the name may hold any bytes, brackets and spaces
/// among them, and need not be UTF-8, so the fields are counted from its last closing bracket,
/// and only what follows it is read as text.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn stat(bytes: &[u8]) -> Option<Stat> {
    let close = bytes.iter().rposition(|b| *b == b')')?;
    let rest = std::str::from_utf8(bytes.get(close + 1..)?).ok()?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let num = |i: usize| f.get(i).and_then(|s| s.parse::<u64>().ok());
    let state = *f.first()?;
    let flags = num(6)?;
    Some(Stat {
        ticks: num(19)?,
        parent: u32::try_from(num(1)?).ok()?,
        group: u32::try_from(num(2)?).ok()?,
        session: u32::try_from(num(3)?).ok()?,
        exited: state == "Z" || state == "X",
        ending: flags & PF_EXITING != 0,
        kernel: flags & PF_KTHREAD != 0,
        // Fields 50 and 51; a kernel that does not give them gives none.
        env: (num(47).unwrap_or(0), num(48).unwrap_or(0)),
    })
}

const PF_EXITING: u64 = 0x0000_0004;
const PF_KTHREAD: u64 = 0x0020_0000;

/// What one look at a Linux process's environment shows: `/proc/<pid>/environ` read between
/// two reads of its `stat` (sidecar.md 6.0, A4, measured on Linux 7.0). Its variables are an
/// answer. **`EACCES` or `EPERM` is a refusal only for a process that is not ending**: the
/// file is the root's, and so refused, both for a process that is not dumpable (or another
/// account's) and for one with no memory (ending, a zombie, a kernel thread); `PF_EXITING`
/// is set before its memory goes and stays. **An empty read is an empty environment only if
/// its `stat` shows the environment's strings set and of no length** (`env_start ==
/// env_end != 0`): an exec gives an empty read before its tables are written (the fields 0),
/// and for a moment while they are (the fields equal, then apart); an ending process gives
/// one once its memory goes. Anything that can be one of these is "not now", never an
/// answer. **That moment of an exec cannot be told from an empty environment by anything
/// it shows** (A4's stated limit): no pause proves it; the close reads it again at each
/// send, and only what is empty at each of its reads stays so.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn environ_look(read: &io::Result<Vec<u8>>, before: Option<&Stat>, after: Option<&Stat>) -> EnvironLook {
    let ending = |s: &Stat| s.exited || s.ending;
    let same = matches!((before, after), (Some(b), Some(a)) if b.ticks == a.ticks);
    match read {
        Ok(bytes) if bytes.iter().any(|b| *b != 0) => EnvironLook::Values,
        Ok(_) => match after {
            None => EnvironLook::NotNow("it read empty and its row is gone".into()),
            Some(a) if !same => EnvironLook::NotNow(format!("it read empty and its row changed (start {:?}, then {})", before.map(|b| b.ticks), a.ticks)),
            Some(a) if ending(a) => EnvironLook::NotNow("it read empty while it is ending".into()),
            Some(a) if a.env.0 != 0 && a.env.0 == a.env.1 => EnvironLook::Empty,
            Some(_) => EnvironLook::NotNow("it read empty while its environment is being set up (an exec)".into()),
        },
        Err(e) => match e.raw_os_error() {
            Some(libc::EACCES | libc::EPERM) => match after {
                Some(a) if same && !ending(a) && !a.kernel => EnvironLook::Refused,
                Some(a) if a.kernel => EnvironLook::NotNow(format!("{e}: it is a kernel thread")),
                Some(_) => EnvironLook::NotNow(format!("{e}: it is ending")),
                None => EnvironLook::NotNow(format!("{e}, and its row is gone")),
            },
            Some(libc::ENOENT | libc::ESRCH) => EnvironLook::NotThere(e.to_string()),
            _ => EnvironLook::Failed(e.to_string()),
        },
    }
}

/// What [`environ_look`] tells.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) enum EnvironLook {
    Values,
    /// Empty, as an empty environment shows (and an exec for a moment, A4's limit).
    Empty,
    Refused,
    NotNow(String),
    NotThere(String),
    Failed(String),
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn row(_: u32) -> io::Result<Option<Row>> {
    Err(io::Error::other("no process table on this system"))
}

/// Why an environment gave no variables (A4): the three answers are kept apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The system's deliberate refusal, positively shown, or an environment with no variable
    /// at all (the same).
    Refused,
    /// The process was not found: gone, if its row says so too.
    NotThere(String),
    /// The system could not show it now: gone, if its row says so; else read again.
    Unavailable(String),
    /// Anything else: the read failed.
    Failed(String),
}

/// What an error of the environment's read is, by the system's own errno: **only an error
/// that nothing but the deliberate refusal gives is a refusal**, only "no such process" may
/// be a process gone, and every other error is a failed read.
///
/// Linux: an errno alone is no refusal either: `EACCES` or `EPERM` on `/proc/<pid>/environ` is
/// given both to a process that is not dumpable and to one that is ending, so it is "not now"
/// here, and a refusal only with what its `stat` shows ([`environ_look`]); a process gone
/// gives `ENOENT` or `ESRCH`.
///
/// macOS (`sysctl_procargsx`, and measured): **no errno is a refusal**. The withheld
/// environment is not an error but a record cut at the end of its arguments ([`procargs`]).
/// `EINVAL` is given for another account's process, a zombie, a process not there, and a
/// process whose task, map or stack is not available, as in an exec or an exit; `EIO` while
/// its memory is replaced by an exec. Both are "could not be shown now", never a refusal.
pub fn refusal(errno: Option<i32>, text: String) -> Refusal {
    #[cfg(target_os = "linux")]
    let (refused, missing, unavailable): (&[i32], &[i32], &[i32]) = (&[], &[libc::ENOENT, libc::ESRCH], &[libc::EACCES, libc::EPERM]);
    #[cfg(target_os = "macos")]
    let (refused, missing, unavailable): (&[i32], &[i32], &[i32]) = (&[], &[libc::ESRCH], &[libc::EINVAL, libc::EIO]);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let (refused, missing, unavailable): (&[i32], &[i32], &[i32]) = (&[], &[], &[]);
    match errno {
        Some(e) if refused.contains(&e) => Refusal::Refused,
        Some(e) if missing.contains(&e) => Refusal::NotThere(text),
        Some(e) if unavailable.contains(&e) => Refusal::Unavailable(text),
        _ => Refusal::Failed(text),
    }
}

/// The variables of a macOS `KERN_PROCARGS2` record of `got` bytes, read into a buffer of
/// `room` bytes, of a process whose pointers are `pointer` bytes, under each reading the
/// record admits, or why there are none. The record: `argc` (four bytes), the executable's
/// path ended by a NUL and padded with NULs, `argc` arguments each ended by a NUL, then, for
/// a process whose environment is shown, the environment's variables and the rest of the
/// strings the system puts there. **The system withholds an environment by cutting the
/// record right after the last argument** (`sysctl_procargsx`, `omit_env_vars`: a restricted
/// process, such as the system's own binaries, read by another), and that shape is the only
/// refusal; a whole record with no variable is an empty environment, the same answer (A4).
///
/// **An empty argument right after the path is a NUL like the padding's**, so the record
/// alone does not say where the arguments begin. The padding is the system's alignment of
/// the path to the process's pointer size (`exec_extract_strings`, and measured: sidecar.md
/// 6.0, A4): the one reading whose padding is that is the record's. A record that fits no
/// such reading (fewer NULs than the alignment asks) is read every way it admits: each count
/// of leading empty arguments the NULs after the path may hold, at most `argc`. Every
/// reading is returned, each its variables (none for one cut or empty); only when every
/// reading is cut or empty is it a refusal.
///
/// Anything short of the whole frame is a failed read: a record that filled its buffer (the
/// system then gives the end of the region and loses its start), a negative `argc`, a path
/// without its NUL, or arguments that no reading can end.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn procargs(bytes: &[u8], room: usize, pointer: usize) -> Result<Vec<Vec<&[u8]>>, Refusal> {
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
    let aligned = (pointer.max(1) - (path + 1) % pointer.max(1)) % pointer.max(1);
    let pads: Vec<usize> = if aligned <= nuls { vec![aligned] } else { (nuls - nuls.min(argc)..=nuls).collect() };
    let mut readings: Vec<Vec<&[u8]>> = Vec::new();
    let mut shown = false;
    let mut why = None;
    for pad in pads {
        // The arguments from the end of this padding, each ended by its NUL.
        let mut r = &after[pad..];
        let mut whole = true;
        for k in 0..argc {
            match r.iter().position(|b| *b == 0) {
                Some(end) => r = &r[end + 1..],
                None => {
                    why.get_or_insert(format!("argument {} of {argc} has no end", k + 1));
                    whole = false;
                    break;
                }
            }
        }
        if !whole {
            continue;
        }
        // Cut right after the arguments: withheld; else its variables, none for an empty
        // environment.
        let vars: Vec<&[u8]> = r.split(|&b| b == 0).take_while(|s| !s.is_empty()).collect();
        shown |= !vars.is_empty();
        if !readings.contains(&vars) {
            readings.push(vars);
        }
    }
    if readings.is_empty() {
        return Err(bad(why.as_deref().unwrap_or("no reading of its arguments")));
    }
    // Every reading cut or empty: withheld, or empty, which is the same (A4).
    if !shown {
        return Err(Refusal::Refused);
    }
    Ok(readings)
}

/// Each variable of `pid`'s environment, as `NAME=value` bytes, given to `each` with the
/// reading it is of, from one read; how many readings; or why there are none ([`refusal`],
/// [`procargs`]).
#[cfg(target_os = "macos")]
fn environment(pid: u32, each: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Refusal> {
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
    let pointer = match pointer(pid) {
        Ok(Some(p)) => p,
        Ok(None) => return Err(Refusal::NotThere(format!("no process {pid}"))),
        Err(e) => return Err(refusal(e.raw_os_error(), e.to_string())),
    };
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut bytes = vec![0u8; room];
    let mut len = room;
    // SAFETY: the call fills at most `len` bytes of the buffer and says how many.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 3, bytes.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return Err(failed());
    }
    bytes.truncate(len);
    let readings = procargs(&bytes, room, pointer)?;
    for (k, vars) in readings.iter().enumerate() {
        vars.iter().for_each(|s| each(k, s));
    }
    Ok(readings.len())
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

#[cfg(target_os = "linux")]
fn environment(pid: u32, each: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Refusal> {
    let stat = || -> Option<Stat> { std::fs::read(format!("/proc/{pid}/stat")).ok().and_then(|b| stat(&b)) };
    let once = || {
        let before = stat();
        let read = std::fs::read(format!("/proc/{pid}/environ"));
        let after = stat();
        let look = environ_look(&read, before.as_ref(), after.as_ref());
        (read, look)
    };
    let (read, look) = once();
    match look {
        EnvironLook::Values => {
            let bytes = read.expect("values are of a read that worked");
            bytes.split(|&b| b == 0).filter(|s| !s.is_empty()).for_each(|s| each(0, s));
            Ok(1)
        }
        // An empty environment, as this read shows it: the close reads it again at each
        // send (A4's stated limit).
        EnvironLook::Empty | EnvironLook::Refused => Err(Refusal::Refused),
        EnvironLook::NotNow(why) => Err(Refusal::Unavailable(why)),
        EnvironLook::NotThere(why) => Err(Refusal::NotThere(why)),
        EnvironLook::Failed(why) => Err(Refusal::Failed(why)),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn environment(_: u32, _: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Refusal> {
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
