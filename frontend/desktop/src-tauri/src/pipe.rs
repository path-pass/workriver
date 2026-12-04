//! Reading a child's output within one deadline, on the calling thread (client.md 3: one clock
//! per start): no reader thread is left behind when the deadline passes or a process the child
//! left holds the pipe open; the pipes close when the reading ends.

use std::os::fd::{AsRawFd, OwnedFd};
use std::time::Instant;

/// One pipe being read: what came, at most `most` bytes.
pub struct Reading {
    fd: Option<OwnedFd>,
    pub got: Vec<u8>,
    most: usize,
}

impl Reading {
    pub fn new(fd: impl Into<OwnedFd>, most: usize) -> Reading {
        Reading { fd: Some(fd.into()), got: Vec::new(), most }
    }

    /// Whether the other end closed it.
    pub fn ended(&self) -> bool {
        self.fd.is_none()
    }
}

/// Why the reading stopped short.
#[derive(Debug, PartialEq, Eq)]
pub enum Cut {
    /// The deadline passed.
    Late,
    /// Pipe `n` gave more than its bound.
    TooLong(usize),
    /// The system refused: its words.
    Failed(String),
}

/// Reads `pipes` until each has ended, or `enough` says what came is enough, before `until`.
/// More than a pipe's bound is a [`Cut::TooLong`], never a shortened answer.
pub fn read(pipes: &mut [Reading], until: Instant, enough: impl Fn(&[Reading]) -> bool) -> Result<(), Cut> {
    loop {
        if enough(pipes) || pipes.iter().all(Reading::ended) {
            return Ok(());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Cut::Late);
        }
        let mut polled: Vec<libc::pollfd> = pipes.iter().filter_map(|p| p.fd.as_ref()).map(|fd| libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        let ms = left.as_millis().clamp(1, i32::MAX as u128) as i32;
        // SAFETY: `polled` is a live array of its length.
        let n = unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, ms) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(Cut::Failed(e.to_string()));
        }
        for (i, p) in pipes.iter_mut().enumerate() {
            let Some(fd) = p.fd.as_ref() else { continue };
            let Some(r) = polled.iter().find(|r| r.fd == fd.as_raw_fd()) else { continue };
            if r.revents == 0 {
                continue;
            }
            let mut chunk = [0u8; 8192];
            // SAFETY: `chunk` is writable for its length; the descriptor is open.
            let got = unsafe { libc::read(fd.as_raw_fd(), chunk.as_mut_ptr().cast(), chunk.len()) };
            if got < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted || e.kind() == std::io::ErrorKind::WouldBlock {
                    continue;
                }
                return Err(Cut::Failed(e.to_string()));
            }
            if got == 0 {
                p.fd = None;
                continue;
            }
            p.got.extend_from_slice(&chunk[..got as usize]);
            if p.got.len() > p.most {
                return Err(Cut::TooLong(i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use super::*;

    fn child(script: &str) -> std::process::Child {
        Command::new("/bin/sh").args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }

    #[test]
    fn both_pipes_are_read_to_their_ends() {
        let mut c = child("printf out; printf err >&2");
        let mut p = [Reading::new(c.stdout.take().unwrap(), 100), Reading::new(c.stderr.take().unwrap(), 100)];
        read(&mut p, Instant::now() + Duration::from_secs(5), |_| false).unwrap();
        assert_eq!((p[0].got.as_slice(), p[1].got.as_slice()), (&b"out"[..], &b"err"[..]));
        c.wait().unwrap();
    }

    /// A process the child left holding the pipe is not waited for past the deadline, and no
    /// thread is left reading.
    #[test]
    fn a_pipe_held_open_ends_at_the_deadline() {
        let mut c = child("printf a; sleep 5 & exit 0");
        let mut p = [Reading::new(c.stdout.take().unwrap(), 100)];
        let t = Instant::now();
        assert_eq!(read(&mut p, Instant::now() + Duration::from_millis(300), |_| false), Err(Cut::Late));
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(p[0].got, b"a");
        c.wait().unwrap();
    }

    #[test]
    fn more_than_the_bound_is_refused_not_cut() {
        let mut c = child("head -c 5000 /dev/zero");
        let mut p = [Reading::new(c.stdout.take().unwrap(), 4096)];
        assert_eq!(read(&mut p, Instant::now() + Duration::from_secs(5), |_| false), Err(Cut::TooLong(0)));
        let _ = c.kill();
        c.wait().unwrap();
    }

    #[test]
    fn enough_stops_the_reading() {
        let mut c = child("printf 'a\\nb\\n'; sleep 5");
        let mut p = [Reading::new(c.stdout.take().unwrap(), 100)];
        let t = Instant::now();
        read(&mut p, Instant::now() + Duration::from_secs(5), |p| p[0].got.ends_with(b"b\n")).unwrap();
        assert!(t.elapsed() < Duration::from_secs(2));
        let _ = c.kill();
        c.wait().unwrap();
    }
}
