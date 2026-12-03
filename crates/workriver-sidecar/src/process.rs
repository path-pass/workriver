//! Processes as the system describes them: carried from the hosted runtime's close
//! (sidecar.md 13: the `WNOWAIT` hold, the group's members, the signals).
//!
//! **A process's start** ([`start`]) is what `harness.json`'s `start` and a `tool` row's
//! `start` hold **[one-way]**: an integer in the system's own measure, microseconds since
//! the epoch on macOS, since boot on Linux. It means something only when compared with
//! another read by this same function on the same machine: the daemon's `observe` reads
//! it so, never otherwise (2.6, D3).

use std::io;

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

/// For a child between fork and exec (`pre_exec`): every descriptor above the standard three
/// is closed at exec, so the program run inherits only its standard streams, whatever its
/// parent was given open (sidecar.md 2.2, 2.4). System calls only: safe between fork and exec.
pub fn only_standard_streams() -> io::Result<()> {
    // SAFETY: getdtablesize has no arguments or failure mode.
    let most = unsafe { libc::getdtablesize() };
    for fd in 3..most {
        // SAFETY: fcntl on a descriptor number; one that is not open answers EBADF, passed over.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
            // SAFETY: as above, on an open descriptor of this process.
            unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
        }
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

/// Waits until `pid`, a child of this process, exits, and leaves it unreaped (`WNOWAIT`):
/// while it is held, its group's id cannot be taken by another. Returns how it ended.
pub fn wait_held(pid: u32) -> io::Result<String> {
    loop {
        // SAFETY: waitid writes a siginfo_t to an initialized, valid pointer.
        let info = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            if libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) == -1 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            info
        };
        // SAFETY: si_status and si_code are valid for a WEXITED result.
        let (code, status) = unsafe { (info.si_code, info.si_status()) };
        return Ok(if code == libc::CLD_EXITED { format!("exited with status {status}") } else { format!("ended by signal {status}") });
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
