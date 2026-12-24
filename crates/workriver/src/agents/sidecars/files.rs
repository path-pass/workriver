//! What the runtime opens, removes and renames inside an instance directory (sidecar.md
//! 2.2): never through a link and never with a wait; `launch.json` and `sidecar.log`.

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use workriver_sidecar::launch as wl;
use workriver_sidecar::protocol::PROTOCOL;

use super::Sidecars;
use crate::access::Role;
use crate::agents::runtime::Launch;

/// The file in a data directory that keeps its tag (6.2).
const TAG: &str = "tag";

/// The data directory `data`'s tag for the marker (sidecar.md 6.2): 12 hexadecimal digits,
/// random, made once by whoever holds `<data>/lock` and kept in `<data>/tag`. Never a constant
/// and never of anything two directories can share (two seeds of one seed name one machine),
/// so two data directories never take each other's processes by their marker. Read; or, when
/// the directory has none, made and written whole (a file of its own beside it, renamed over
/// the name). Its caller holds the directory's lock.
pub fn tag(data: &Path) -> Result<String, String> {
    if let Some(t) = read_tag(data)? {
        return Ok(t);
    }
    let mut b = [0u8; 6];
    crate::ids::random(&mut b);
    let t = crate::ids::hex(&b);
    let (tmp, path) = (data.join(format!("{TAG}.new")), data.join(TAG));
    let written = match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
    .and_then(|()| OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&tmp))
    .and_then(|mut f| f.write_all(t.as_bytes()).and_then(|()| f.sync_all()))
    .and_then(|()| std::fs::rename(&tmp, &path));
    written.map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
    Ok(t)
}

/// The tag `data` keeps (6.2), read without its lock; none when it keeps none. One that is
/// not a regular file or not 12 hexadecimal digits is an error, never a tag.
pub fn read_tag(data: &Path) -> Result<Option<String>, String> {
    let path = data.join(TAG);
    let Some(bytes) = wl::read_file(&path, 64, false, || Ok(())).map_err(|e| format!("{} {e}", path.display()))? else {
        return Ok(None)
    };
    let text = std::str::from_utf8(&bytes).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    let t = text.trim();
    if t.len() != 12 || !t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(format!("{} holds no tag", path.display()));
    }
    Ok(Some(t.to_string()))
}

/// `sidecar.log` is moved aside when it is over this (2.2).
const LOG_MOST: u64 = 10 * 1024 * 1024;

fn c_name(name: &str) -> std::io::Result<CString> {
    CString::new(name).map_err(|_| std::io::Error::other("a name with a NUL"))
}

/// `name` in the directory `dir`, opened with `flags`, never through a link and never with a
/// wait (2.2): only a regular file is given back, blocking as files do.
fn open_in(dir: &File, name: &str, flags: libc::c_int) -> std::io::Result<File> {
    let n = c_name(name)?;
    // SAFETY: a valid directory descriptor and a NUL-terminated name; the descriptor returned
    // is owned by the File made of it.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), n.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK, 0o600 as libc::c_uint) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and is owned by no one else.
    let f = unsafe { File::from_raw_fd(fd) };
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other(format!("{name} is not a regular file")));
    }
    // SAFETY: fcntl on the descriptor just opened: the flags it has, without O_NONBLOCK.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(f)
}

/// Removes `name` from `dir` (a link itself, never what it names); not there is no error.
fn unlink_in(dir: &File, name: &str) -> std::io::Result<()> {
    let n = c_name(name)?;
    // SAFETY: a valid directory descriptor and a NUL-terminated name.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), n.as_ptr(), 0) } == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }
}

fn rename_in(dir: &File, from: &str, to: &str) -> std::io::Result<()> {
    let (f, t) = (c_name(from)?, c_name(to)?);
    // SAFETY: valid directory descriptors and NUL-terminated names.
    if unsafe { libc::renameat(dir.as_raw_fd(), f.as_ptr(), dir.as_raw_fd(), t.as_ptr()) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

fn role(r: Role) -> &'static str {
    match r {
        Role::Manager => "manager",
        Role::Teamlead => "teamlead",
        Role::Worker => "worker",
    }
}

/// Make both places on the machine executing the start. Unlike an instance
/// directory a project's existing contents and permissions belong to its user.
pub(crate) fn project_places(data: &Path, project: &crate::ids::ProjectId) -> Result<(PathBuf, PathBuf), String> {
    use std::os::unix::fs::DirBuilderExt;
    let manager = crate::projects::manager_dir(data, project);
    let repo = crate::projects::project_dir(data, project);
    for place in [&manager, &repo] {
        for path in [place.parent().unwrap(), place.as_path()] {
            match std::fs::DirBuilder::new().mode(0o700).create(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let m = path.symlink_metadata().map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
                    if !m.is_dir() { return Err(format!("{} must be a directory, not a link or file", path.display())) }
                }
                Err(e) => return Err(format!("{} cannot be made: {e}", path.display())),
            }
        }
    }
    Ok((manager, repo))
}

impl Sidecars {
    pub(super) fn launch_file(&self, l: &Launch, harness_path: PathBuf, dir: &File, agents: &File) -> Result<(), String> {
        let (manager, repo) = project_places(&self.s.data, &l.project)?;
        let file = wl::Launch {
            protocol: PROTOCOL,
            agent: l.agent.to_string(),
            generation: l.generation,
            role: role(l.role).into(),
            name: l.name.clone(),
            harness: l.harness.clone(),
            harness_path,
            model: l.model.clone(),
            dir: match l.role {
                Role::Manager => manager,
                Role::Teamlead => repo,
                Role::Worker if l.dir.is_empty() => repo,
                Role::Worker => PathBuf::from(&l.dir),
            },
            resume: l.resume.clone(),
            daemon: format!("ws://127.0.0.1:{}/api/sidecar", self.s.port),
            home: self.s.data.clone(),
            port: self.s.port,
            path: self.s.path.clone(),
            marker: self.marker(l),
            guide: Some({
                use sha2::{Digest, Sha256};
                let text = match l.role {
                    Role::Manager => crate::guides::MANAGER,
                    Role::Teamlead => crate::guides::TEAMLEAD,
                    Role::Worker => crate::guides::WORKER,
                };
                wl::Guide { hash: crate::ids::hex(&Sha256::digest(text)), text: text.into() }
            }),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > wl::LAUNCH_MOST {
            return Err(format!("{} is {} bytes, over the limit of {}", wl::LAUNCH_FILE, bytes.len(), wl::LAUNCH_MOST));
        }
        // The launch mark must not outlive these bytes or their name (2.2).
        let sync = File::sync_all;
        #[cfg(test)]
        let sync = |file: &File| {
            let other = self.gates().launch_sync.and_then(|check| check(file));
            sync(other.as_ref().unwrap_or(file))
        };
        // Remove any old temporary name without following a link.
        let tmp = format!("{}.tmp", wl::LAUNCH_FILE);
        let written = unlink_in(dir, &tmp)
            .and_then(|()| open_in(dir, &tmp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL))
            .and_then(|mut f| f.write_all(&bytes).and_then(|()| sync(&f)))
            .and_then(|()| rename_in(dir, &tmp, wl::LAUNCH_FILE))
            .and_then(|()| sync(dir))
            .and_then(|()| sync(agents));
        written.map_err(|e| format!("{} cannot be written: {e}", wl::LAUNCH_FILE))
    }

    pub(super) fn marker(&self, l: &Launch) -> String {
        format!("{}/{}/{}", l.agent, l.generation, self.s.tag)
    }

    /// `sidecar.log`, appended to; moved to `sidecar.log.1` first when it is over 10 MiB.
    /// Never opened through a link: one left there is removed and the log made new.
    pub(super) fn log(dir: &File) -> std::io::Result<File> {
        const LOG: &str = "sidecar.log";
        let append = libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT;
        let f = match open_in(dir, LOG, append) {
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                unlink_in(dir, LOG)?;
                open_in(dir, LOG, append | libc::O_EXCL)?
            }
            r => r?,
        };
        if f.metadata()?.len() > LOG_MOST {
            rename_in(dir, LOG, "sidecar.log.1")?;
            return open_in(dir, LOG, append | libc::O_EXCL);
        }
        Ok(f)
    }
}
