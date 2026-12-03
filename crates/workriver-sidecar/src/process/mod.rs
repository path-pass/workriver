//! Processes as the system describes them: carried from the hosted runtime's close
//! (sidecar.md 13: the `WNOWAIT` hold, the group's members, the signals), and rule A of
//! sidecar.md 6.0: the table ([`table`]), the set and its one send ([`set`]), and, under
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

pub use table::{FileId, Holds, Identity, Row, System, Table, Var, boot};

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

/// The members of process group `group`.
#[cfg(target_os = "macos")]
pub fn members(group: u32) -> io::Result<Vec<u32>> {
    use libproc::processes::{ProcFilter, pids_by_type};
    pids_by_type(ProcFilter::ByProgramGroup { pgrpid: group })
}

#[cfg(target_os = "linux")]
pub fn members(group: u32) -> io::Result<Vec<u32>> {
    use procfs::process::all_processes;
    let processes = all_processes().map_err(io::Error::other)?;
    Ok(processes
        .filter_map(Result::ok)
        .filter_map(|process| {
            let stat = process.stat().ok()?;
            (stat.pgrp == group as i32).then_some(stat.pid as u32)
        })
        .collect())
}

/// How the wait for a held child ended.
#[derive(Debug)]
pub enum Waited<G> {
    /// It exited and is still held, unreaped (`WNOWAIT`): its pid names nothing else.
    Held(String),
    /// The wait that took a stop's report reaped it after all, under the caller's hold `G`.
    Reaped(String, G),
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

/// Signals process group `group`. The caller still holds the group's leader unreaped.
pub fn signal_group(group: u32, sig: libc::c_int) -> io::Result<()> {
    // SAFETY: a negative pid addresses only the group with that id.
    if unsafe { libc::kill(-(group as libc::pid_t), sig) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ESRCH) { Ok(()) } else { Err(e) }
}
