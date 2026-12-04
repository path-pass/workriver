//! Processes as the system describes them: carried from the hosted runtime's close
//! (sidecar.md 13: the `WNOWAIT` hold), and rule A of sidecar.md 6.0, under which no group
//! is ever signalled: the table ([`table`]), the set and its one send ([`set`]), and, under
//! `testing`, a table a test scripts ([`scripted`]).
//!
//! **A process's start** ([`start`]) is what `harness.json`'s `start` and a `tool` row's
//! `start` hold **[one-way]**: an integer in the system's own measure, microseconds since
//! the epoch on macOS, since boot on Linux. It means something only when compared with
//! another read by this same function on the same machine: the daemon's `observe` reads
//! it so, never otherwise (2.6, D3).

use std::io;

pub mod set;
pub mod table;
#[cfg(any(test, feature = "testing"))]
pub mod scripted;
#[cfg(test)]
mod tests;

pub use table::{Env, FileId, Holds, Identity, Row, System, Table, Until, Var, boot};

/// A child this process holds, and whether it still holds it (6.0, A1 "we made it"; A3):
/// running, exited and held unreaped (its pid names nothing else), reaped (its pid is
/// nobody's), or lost (a wait for it failed). **Every reap and every signal to the child take
/// its one lock**, so a signal is never sent to a pid that a wait reaped meanwhile. Clones
/// share it. **Its pid is a fact only while it is held** ([`ChildHold::live`]): what the
/// pid ties (its group, its session, the parent chain under it, where a chain stops short of
/// the daemon) is read only under a [`Live`].
#[derive(Clone, Debug)]
pub struct ChildHold {
    pid: u32,
    state: std::sync::Arc<std::sync::Mutex<ChildState>>,
}

/// Where a held child stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildState {
    Running,
    /// It exited and is held unreaped.
    Exited,
    /// It was reaped: never signalled, and its pid ties nothing.
    Reaped,
    /// A wait for it failed (A4: a failed read is never an answer): nothing says it exited,
    /// and nothing says its pid is still its own. Never signalled, its pid ties nothing, and
    /// its end is not known: it is `unverifiable`, never `ended`.
    Lost,
}

/// The held child's pid while it is a fact: its lock taken, and the child running or
/// exited and unreaped. No reap happens while a `Live` is had, so the pid, and its group's
/// and session's numbers, are the child's for as long as it is had. Only [`ChildHold::live`]
/// makes one.
pub struct Live<'a> {
    pid: u32,
    state: std::sync::MutexGuard<'a, ChildState>,
}

impl Live<'_> {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Whether it still runs (it has not exited).
    pub fn running(&self) -> bool {
        *self.state == ChildState::Running
    }
}

impl ChildHold {
    /// A child just started, running.
    pub fn new(pid: u32) -> ChildHold {
        ChildHold { pid, state: std::sync::Arc::new(std::sync::Mutex::new(ChildState::Running)) }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The lock every reap and every signal to the child takes.
    pub fn lock(&self) -> std::sync::MutexGuard<'_, ChildState> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Where it stands now.
    pub fn state(&self) -> ChildState {
        *self.lock()
    }

    /// Whether its pid is still its own: running, or exited and held.
    pub fn held(&self) -> bool {
        matches!(self.state(), ChildState::Running | ChildState::Exited)
    }

    /// Its pid as a fact, under its lock, while it is held; none once it is reaped or lost.
    pub fn live(&self) -> Option<Live<'_>> {
        let state = self.lock();
        matches!(*state, ChildState::Running | ChildState::Exited).then_some(Live { pid: self.pid, state })
    }
}

/// Makes this process keep its children waitable until it reaps them (6.0, A3: a held
/// child's pid is its own only while it is unreaped, and a child the system reaps by itself
/// may have its number taken before a signal): SIGCHLD ignored is set back to its default,
/// `SA_NOCLDWAIT` is cleared, and the action is read again. Why not, when it cannot be read,
/// set, or does not hold after: then nothing may be started.
pub fn keep_children() -> Result<(), String> {
    let read = || {
        // SAFETY: reads this process's action for SIGCHLD into a zeroed struct.
        let mut a: libc::sigaction = unsafe { std::mem::zeroed() };
        if unsafe { libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut a) } != 0 {
            return Err(format!("the action for SIGCHLD cannot be read: {}", io::Error::last_os_error()));
        }
        Ok(a)
    };
    let reaps = |a: &libc::sigaction| a.sa_sigaction == libc::SIG_IGN || a.sa_flags & libc::SA_NOCLDWAIT != 0;
    let mut a = read()?;
    if reaps(&a) {
        if a.sa_sigaction == libc::SIG_IGN {
            a.sa_sigaction = libc::SIG_DFL;
        }
        a.sa_flags &= !libc::SA_NOCLDWAIT;
        // SAFETY: sets this process's action for SIGCHLD from a struct read just before.
        if unsafe { libc::sigaction(libc::SIGCHLD, &a, std::ptr::null_mut()) } != 0 {
            return Err(format!("the action for SIGCHLD cannot be set: {}", io::Error::last_os_error()));
        }
    }
    if reaps(&read()?) {
        return Err("this process still lets the system reap its children (SIGCHLD ignored or SA_NOCLDWAIT)".into());
    }
    Ok(())
}

/// When process `pid` of this account started, in the system's own measure (microseconds
/// on macOS, from boot on Linux); none if it is not this account's or not there.
#[cfg(target_os = "macos")]
pub fn start(pid: u32) -> Option<u64> {
    let k = libproc::libproc::proc_pid::kproc_info_raw(pid as i32).ok()?;
    // SAFETY: getuid has no arguments or failure mode.
    if k.kp_proc.p_pid as u32 != pid || k.kp_eproc.e_ucred.cr_uid != unsafe { libc::getuid() } {
        return None;
    }
    Some((k.kp_proc.p_un.tv_sec.max(0) as u64) * 1_000_000 + k.kp_proc.p_un.tv_usec.max(0) as u64)
}

#[cfg(target_os = "linux")]
pub fn start(pid: u32) -> Option<u64> {
    let p = procfs::process::Process::new(pid as i32).ok()?;
    // SAFETY: getuid has no arguments or failure mode.
    if p.uid().ok()? != unsafe { libc::getuid() } {
        return None;
    }
    let s = p.stat().ok()?;
    Some(s.starttime * 1_000_000 / procfs::ticks_per_second())
}

/// The parent of process `pid` of this account; none if it is not this account's or not there.
#[cfg(target_os = "macos")]
pub fn parent(pid: u32) -> Option<u32> {
    let k = libproc::libproc::proc_pid::kproc_info_raw(pid as i32).ok()?;
    // SAFETY: getuid has no arguments or failure mode.
    if k.kp_proc.p_pid as u32 != pid || k.kp_eproc.e_ucred.cr_uid != unsafe { libc::getuid() } {
        return None;
    }
    Some(k.kp_eproc.e_ppid as u32)
}

#[cfg(target_os = "linux")]
pub fn parent(pid: u32) -> Option<u32> {
    let p = procfs::process::Process::new(pid as i32).ok()?;
    // SAFETY: getuid has no arguments or failure mode.
    if p.uid().ok()? != unsafe { libc::getuid() } {
        return None;
    }
    Some(p.stat().ok()?.ppid as u32)
}

/// Whether process `pid`, started at `start` (as [`start`] reads it), still runs: `false`
/// when no process of this account has that pid and start time, or when it has exited and
/// is not reaped yet; why not, when the system cannot be asked (sidecar.md 2.6: dead only
/// on evidence).
#[cfg(target_os = "macos")]
pub fn running(pid: u32, start: u64) -> Result<bool, String> {
    let mut mib: [libc::c_int; 4] = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid as libc::c_int];
    // SAFETY: a plain C struct that sysctl fills; zeroed is a valid value of it.
    let mut info: libproc::kinfo::KinfoProc = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libproc::kinfo::KinfoProc>();
    // SAFETY: the buffer and its size are this struct's own.
    let r = unsafe { libc::sysctl(mib.as_mut_ptr(), 4, std::ptr::addr_of_mut!(info).cast(), &mut size, std::ptr::null_mut(), 0) };
    if r != 0 {
        return Err(format!("process {pid} cannot be read: {}", io::Error::last_os_error()));
    }
    // SAFETY: getuid has no arguments or failure mode.
    if size == 0 || info.kp_proc.p_pid as u32 != pid || info.kp_eproc.e_ucred.cr_uid != unsafe { libc::getuid() } {
        return Ok(false);
    }
    let started = (info.kp_proc.p_un.tv_sec.max(0) as u64) * 1_000_000 + info.kp_proc.p_un.tv_usec.max(0) as u64;
    Ok(started == start && info.kp_proc.p_stat as u32 != libc::SZOMB)
}

#[cfg(target_os = "linux")]
pub fn running(pid: u32, start: u64) -> Result<bool, String> {
    let p = match procfs::process::Process::new(pid as i32) {
        Ok(p) => p,
        Err(procfs::ProcError::NotFound(_)) => return Ok(false),
        Err(e) => return Err(format!("process {pid} cannot be read: {e}")),
    };
    let stat = match p.stat() {
        Ok(s) => s,
        Err(procfs::ProcError::NotFound(_)) => return Ok(false),
        Err(e) => return Err(format!("process {pid} cannot be read: {e}")),
    };
    // SAFETY: getuid has no arguments or failure mode.
    if p.uid().map_err(|e| format!("process {pid} cannot be read: {e}"))? != unsafe { libc::getuid() } {
        return Ok(false);
    }
    Ok(stat.starttime * 1_000_000 / procfs::ticks_per_second() == start && stat.state != 'Z' && stat.state != 'X')
}

/// What a child keeps of its parent's descriptors: its standard streams only (sidecar.md
/// 2.2, 2.4). Made in the parent before the spawn; [`StandardStreams::apply`] runs in the
/// child between fork and exec, with system calls only and no allocation. The descriptors are
/// found by listing what is open, not by the descriptor limit (a process may hold one above a
/// limit it lowered later).
pub struct StandardStreams {
    /// The room the list of open descriptors is read into, made in the parent.
    #[cfg(target_os = "macos")]
    room: Vec<libc::proc_fdinfo>,
}

/// Descriptors that may be opened between the measure and the fork, beyond those open then.
#[cfg(target_os = "macos")]
const SLACK: usize = 1024;

impl StandardStreams {
    #[cfg(target_os = "macos")]
    pub fn new() -> io::Result<StandardStreams> {
        // SAFETY: with no buffer, proc_pidinfo answers the size the list needs.
        let bytes = unsafe { libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        if bytes < 0 {
            return Err(io::Error::last_os_error());
        }
        let n = bytes as usize / std::mem::size_of::<libc::proc_fdinfo>() + SLACK;
        Ok(StandardStreams { room: vec![libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 }; n] })
    }

    #[cfg(target_os = "linux")]
    pub fn new() -> io::Result<StandardStreams> {
        Ok(StandardStreams {})
    }

    /// In the child, between fork and exec: every open descriptor above the standard three is
    /// marked close-on-exec. An error, which fails the spawn, when the list cannot be read or
    /// did not fit, or a descriptor cannot be marked.
    #[cfg(target_os = "macos")]
    pub fn apply(&mut self) -> io::Result<()> {
        let size = std::mem::size_of::<libc::proc_fdinfo>();
        let room = (self.room.len() * size) as libc::c_int;
        // SAFETY: the buffer and its size are this struct's own; a system call, no allocation.
        let bytes = unsafe { libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDLISTFDS, 0, self.room.as_mut_ptr().cast(), room) };
        if bytes <= 0 {
            return Err(io::Error::last_os_error());
        }
        if bytes >= room {
            // The list may be cut short: some descriptor might not be in it.
            return Err(io::Error::from_raw_os_error(libc::EMFILE));
        }
        for info in &self.room[..bytes as usize / size] {
            let fd = info.proc_fd;
            if fd <= 2 {
                continue;
            }
            mark(fd)?;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn apply(&mut self) -> io::Result<()> {
        // The kernel marks every open descriptor from 3 on, whatever the limit (Linux 5.11).
        // SAFETY: a system call on this process's own descriptors.
        if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Descriptor `fd`, open, marked close-on-exec; an error if it cannot be.
#[cfg(target_os = "macos")]
fn mark(fd: libc::c_int) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor of this process.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above.
    if flags & libc::FD_CLOEXEC == 0 && unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The session of process `pid` (`getsid`); none if it is not there or cannot be read.
pub fn session(pid: u32) -> Option<u32> {
    let pid = libc::pid_t::try_from(pid).ok()?;
    // SAFETY: getsid takes a pid and touches no memory.
    let sid = unsafe { libc::getsid(pid) };
    u32::try_from(sid).ok().filter(|s| *s > 0)
}

/// How the wait for a held child ended.
#[derive(Debug)]
pub enum Waited<G> {
    /// It exited and is still held, unreaped (`WNOWAIT`): its pid names nothing else.
    Held(String),
    /// The wait that took a stop's report reaped it after all, under the caller's hold `G`.
    Reaped(String, G),
}

/// Whether `pid`, a child of this process, has exited, without waiting and without reaping
/// it (`WNOWAIT`): how, if it has. A stop or a continue is no exit.
pub fn exited(pid: u32) -> io::Result<Option<String>> {
    loop {
        // SAFETY: waitid writes a siginfo_t to an initialized, valid pointer.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        if unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT | libc::WNOHANG) } == -1 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        // SAFETY: si_pid and si_status are valid for a child's report; zero: nothing to report.
        let (code, status) = (info.si_code, unsafe { info.si_status() });
        if unsafe { info.si_pid() } == 0 || matches!(code, libc::CLD_STOPPED | libc::CLD_CONTINUED | libc::CLD_TRAPPED) {
            return Ok(None);
        }
        return Ok(Some(ended(code, status)));
    }
}

/// How a child ended, from what `waitid` reported.
fn ended(code: libc::c_int, status: libc::c_int) -> String {
    if code == libc::CLD_EXITED { format!("exited with status {status}") } else { format!("ended by signal {status}") }
}

/// Waits until `pid`, a child of this process, exits, and leaves it unreaped (`WNOWAIT`):
/// while it is held its pid, and its group's and session's numbers, cannot be another's.
///
/// macOS reports a stop or a continue to a wait that asked for exits only: a stopped child
/// has not exited. That report is taken by a wait that asks for no exit, under `hold` (the
/// caller's lock, the one its signals to the child take), since that wait may reap a child
/// that exited meanwhile: then [`Waited::Reaped`] gives the hold back, still taken.
pub fn wait_exit<G>(pid: u32, mut hold: impl FnMut() -> G) -> io::Result<Waited<G>> {
    loop {
        // SAFETY: waitid writes a siginfo_t to an initialized, valid pointer.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        if unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) } == -1 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        // SAFETY: si_status is valid for a child's report.
        let (code, status) = (info.si_code, unsafe { info.si_status() });
        if !matches!(code, libc::CLD_STOPPED | libc::CLD_CONTINUED | libc::CLD_TRAPPED) {
            return Ok(Waited::Held(ended(code, status)));
        }
        let guard = hold();
        let mut taken: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: as above; it asks for no exit and does not block.
        unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut taken, libc::WSTOPPED | libc::WCONTINUED | libc::WNOHANG) };
        if matches!(taken.si_code, libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED) {
            // SAFETY: `taken` was filled by `waitid` for a child's exit.
            return Ok(Waited::Reaped(ended(taken.si_code, unsafe { taken.si_status() }), guard));
        }
    }
}
